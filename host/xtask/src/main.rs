use std::{
    env, fs,
    io::{BufRead, BufReader, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    process::{Command, ExitCode, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

const KERNEL_TARGET: &str = "x86_64-unknown-none";
const UEFI_TARGET: &str = "x86_64-unknown-uefi";
const SERVICES: &[&str] = &["net", "audio", "stt", "agent", "mcp", "desktop"];
const MARKERS: &[&str] = &["KERNEL_ENTRY", "HEAP_READY", "TIMER_ALIVE"];
const LATER_MARKERS: &[&str] = &["NIC_READY", "NET_DHCP_LEASE", "AUDIO_READY"];

fn main() -> ExitCode {
    match dispatch() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("xtask: {error}");
            ExitCode::FAILURE
        }
    }
}

fn dispatch() -> Result<(), String> {
    let mut args = env::args().skip(1);
    match args.next().as_deref() {
        Some("build") => build(),
        Some("user-elf") => user_elf_command(args.collect()),
        Some("run") => run(args.collect(), false),
        Some("test") => run(args.collect(), true),
        Some("check") => check(),
        _ => Err("usage: cargo xtask <build|run|test|check> [options]".into()),
    }
}

fn root() -> Result<PathBuf, String> {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    manifest
        .parent()
        .and_then(Path::parent)
        .map(Path::to_path_buf)
        .ok_or("xtask has no repository parent".into())
}

fn cargo(args: &[&str]) -> Result<(), String> {
    let status = Command::new("cargo")
        .args(args)
        .current_dir(root()?)
        .status()
        .map_err(|e| format!("starting cargo: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("cargo {} failed ({status})", args.join(" ")))
    }
}

fn build() -> Result<(), String> {
    build_for_test(false)
}

fn build_for_test(test_boot: bool) -> Result<(), String> {
    let mut kernel_args = vec![
        "build",
        "--release",
        "-p",
        "aion-kernel",
        "--target",
        KERNEL_TARGET,
    ];
    if test_boot {
        kernel_args.extend(["--features", "test-boot"]);
    }
    cargo(&kernel_args)?;
    cargo(&[
        "build",
        "--release",
        "-p",
        "aion-loader-uefi",
        "--target",
        UEFI_TARGET,
    ])?;
    let root = root()?;
    create_data_image(&root)?;
    let esp = root.join("build/esp");
    if esp.exists() {
        fs::remove_dir_all(&esp).map_err(|e| format!("cleaning ESP: {e}"))?;
    }
    fs::create_dir_all(esp.join("EFI/BOOT")).map_err(|e| format!("creating ESP: {e}"))?;
    fs::create_dir_all(esp.join("AION/MOD"))
        .map_err(|e| format!("creating module directory: {e}"))?;
    copy(
        root.join(format!("target/{UEFI_TARGET}/release/aion-loader-uefi.efi")),
        esp.join("EFI/BOOT/BOOTX64.EFI"),
    )?;
    copy(
        root.join(format!("target/{KERNEL_TARGET}/release/aion-kernel")),
        esp.join("AION/KERNEL64.ELF"),
    )?;
    fs::write(esp.join("AION/INIT.ELF"), user_elf(&[]))
        .map_err(|e| format!("writing INIT.ELF: {e}"))?;
    let modules = root.join("build/modules");
    if modules.is_dir() {
        for entry in fs::read_dir(modules).map_err(|e| format!("listing build/modules: {e}"))? {
            let entry = entry.map_err(|e| e.to_string())?;
            if entry.file_type().map_err(|e| e.to_string())?.is_file() {
                copy(entry.path(), esp.join("AION/MOD").join(entry.file_name()))?;
            }
        }
    }
    Ok(())
}

/// Create a small, empty FAT32 volume for the writable `/DATA` disk.
/// The formatter writes the MBR, BPB, FSInfo, backup boot sector and FATs.
fn create_data_image(root: &Path) -> Result<(), String> {
    const SECTOR: u64 = 512;
    const DISK_SECTORS: u32 = 131_072; // 64 MiB
    const PARTITION_LBA: u32 = 2_048; // 1 MiB alignment
    const PARTITION_SECTORS: u32 = DISK_SECTORS - PARTITION_LBA;
    const RESERVED: u32 = 32;
    const FAT_SECTORS: u32 = 1_024;
    const FAT_COUNT: u32 = 2;
    const ROOT_CLUSTER: u32 = 2;
    let image_path = root.join("build/data.img");
    fs::create_dir_all(image_path.parent().ok_or("data image has no parent")?)
        .map_err(|e| format!("creating build directory: {e}"))?;
    if image_path
        .metadata()
        .is_ok_and(|metadata| metadata.len() == u64::from(DISK_SECTORS) * SECTOR)
    {
        return Ok(());
    }
    let mut image = fs::File::create(&image_path)
        .map_err(|e| format!("creating {}: {e}", image_path.display()))?;
    image
        .set_len(u64::from(DISK_SECTORS) * SECTOR)
        .map_err(|e| format!("sizing data image: {e}"))?;

    let mut mbr = [0u8; 512];
    let partition = 446;
    mbr[partition + 4] = 0x0c; // FAT32 LBA
    mbr[partition + 8..partition + 12].copy_from_slice(&PARTITION_LBA.to_le_bytes());
    mbr[partition + 12..partition + 16].copy_from_slice(&PARTITION_SECTORS.to_le_bytes());
    mbr[510..512].copy_from_slice(&[0x55, 0xaa]);
    write_sector(&mut image, 0, &mbr)?;

    let cluster_count = PARTITION_SECTORS - RESERVED - FAT_COUNT * FAT_SECTORS;
    let mut boot = [0u8; 512];
    boot[0..3].copy_from_slice(&[0xeb, 0x58, 0x90]);
    boot[3..11].copy_from_slice(b"AIONFAT ");
    boot[11..13].copy_from_slice(&512u16.to_le_bytes());
    boot[13] = 1;
    boot[14..16].copy_from_slice(&(RESERVED as u16).to_le_bytes());
    boot[16] = FAT_COUNT as u8;
    boot[21] = 0xf8;
    boot[24..26].copy_from_slice(&63u16.to_le_bytes());
    boot[26..28].copy_from_slice(&255u16.to_le_bytes());
    boot[28..32].copy_from_slice(&PARTITION_LBA.to_le_bytes());
    boot[32..36].copy_from_slice(&PARTITION_SECTORS.to_le_bytes());
    boot[36..40].copy_from_slice(&FAT_SECTORS.to_le_bytes());
    boot[40..42].copy_from_slice(&0u16.to_le_bytes());
    boot[42..44].copy_from_slice(&0u16.to_le_bytes());
    boot[44..48].copy_from_slice(&ROOT_CLUSTER.to_le_bytes());
    boot[48..50].copy_from_slice(&1u16.to_le_bytes());
    boot[50..52].copy_from_slice(&6u16.to_le_bytes());
    boot[64] = 0x80;
    boot[66] = 0x29;
    boot[67..71].copy_from_slice(&0x41494f4eu32.to_le_bytes());
    boot[71..82].copy_from_slice(b"AION DATA  ");
    boot[82..90].copy_from_slice(b"FAT32   ");
    boot[510..512].copy_from_slice(&[0x55, 0xaa]);
    write_sector(&mut image, u64::from(PARTITION_LBA), &boot)?;
    write_sector(&mut image, u64::from(PARTITION_LBA + 6), &boot)?;

    let mut fsinfo = [0u8; 512];
    fsinfo[0..4].copy_from_slice(&0x4161_5252u32.to_le_bytes());
    fsinfo[484..488].copy_from_slice(&0x6141_7272u32.to_le_bytes());
    fsinfo[488..492].copy_from_slice(&cluster_count.saturating_sub(1).to_le_bytes());
    fsinfo[492..496].copy_from_slice(&3u32.to_le_bytes());
    fsinfo[508..512].copy_from_slice(&0xaa55_0000u32.to_le_bytes());
    write_sector(&mut image, u64::from(PARTITION_LBA + 1), &fsinfo)?;
    write_sector(&mut image, u64::from(PARTITION_LBA + 7), &fsinfo)?;

    let fat_start = u64::from(PARTITION_LBA + RESERVED);
    for copy in 0..FAT_COUNT {
        let mut first = [0u8; 512];
        first[0..4].copy_from_slice(&0x0fff_fff8u32.to_le_bytes());
        first[4..8].copy_from_slice(&0x0fff_ffffu32.to_le_bytes());
        first[8..12].copy_from_slice(&0x0fff_ffffu32.to_le_bytes());
        write_sector(
            &mut image,
            fat_start + u64::from(copy * FAT_SECTORS),
            &first,
        )?;
    }
    image
        .flush()
        .map_err(|e| format!("flushing data image: {e}"))?;
    Ok(())
}

fn write_sector(image: &mut fs::File, sector: u64, bytes: &[u8; 512]) -> Result<(), String> {
    image
        .seek(SeekFrom::Start(sector * 512))
        .and_then(|_| image.write_all(bytes))
        .map_err(|e| format!("writing FAT32 sector {sector}: {e}"))
}

fn copy(from: PathBuf, to: PathBuf) -> Result<(), String> {
    fs::copy(&from, &to)
        .map(|_| ())
        .map_err(|e| format!("copying {}: {e}", from.display()))
}

fn user_elf(extra: &[&str]) -> Vec<u8> {
    const BASE: u64 = 0x0040_0000;
    const PAGE: usize = 4096;
    const MESSAGE: &[u8] = b"AION: USER_HELLO\n";
    let mut code = vec![0xb8, 1, 0, 0, 0, 0xbf];
    code.extend_from_slice(&((BASE + PAGE as u64 + 64) as u32).to_le_bytes());
    code.extend_from_slice(&[0xbe]);
    code.extend_from_slice(&(MESSAGE.len() as u32).to_le_bytes());
    code.extend_from_slice(&[0xcd, 0x80]);
    if extra.contains(&"--fault") {
        code.extend_from_slice(&[0x31, 0xc9, 0x31, 0xd2, 0x31, 0xc0, 0xf7, 0xf1]);
    }
    if extra.contains(&"--kernel-read") {
        code.extend_from_slice(&[
            0x48, 0xb8, 0, 0, 0, 0x80, 0xff, 0xff, 0xff, 0xff, 0x48, 0x8b, 0,
        ]);
    }
    if extra.contains(&"--code-write") {
        code.extend_from_slice(&[0x48, 0xb8]);
        code.extend_from_slice(&(BASE + PAGE as u64 + 64).to_le_bytes());
        code.extend_from_slice(&[0xc6, 0, 0x41]);
    }
    code.extend_from_slice(&[0xb8, 0, 0, 0, 0, 0x31, 0xff, 0xcd, 0x80, 0x0f, 0x0b]);
    code.resize(64, 0x90);
    code.extend_from_slice(MESSAGE);
    let mut out = Vec::new();
    out.extend_from_slice(b"\x7fELF\x02\x01\x01\0\0\0\0\0\0\0\0\0");
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&62u16.to_le_bytes());
    out.extend_from_slice(&1u32.to_le_bytes());
    out.extend_from_slice(&(BASE + PAGE as u64).to_le_bytes());
    out.extend_from_slice(&64u64.to_le_bytes());
    out.extend_from_slice(&0u64.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&64u16.to_le_bytes());
    out.extend_from_slice(&56u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&1u32.to_le_bytes());
    out.extend_from_slice(&5u32.to_le_bytes());
    out.extend_from_slice(&(PAGE as u64).to_le_bytes());
    out.extend_from_slice(&(BASE + PAGE as u64).to_le_bytes());
    out.extend_from_slice(&(BASE + PAGE as u64).to_le_bytes());
    out.extend_from_slice(&((code.len()) as u64).to_le_bytes());
    out.extend_from_slice(&(code.len() as u64).to_le_bytes());
    out.extend_from_slice(&(PAGE as u64).to_le_bytes());
    out.resize(PAGE, 0);
    out.extend_from_slice(&code);
    if extra.contains(&"--bad-magic") {
        out[..4].copy_from_slice(b"BAD!");
    }
    if extra.contains(&"--truncated") {
        out.truncate(32);
    }
    if extra.contains(&"--oversized") {
        out.resize(64 * 1024 + 1, 0);
    }
    out
}

fn user_elf_command(args: Vec<String>) -> Result<(), String> {
    let mut output = None;
    let mut modes = Vec::new();
    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            "--output" => {
                index += 1;
                output = Some(PathBuf::from(
                    args.get(index).ok_or("--output needs a path")?,
                ));
            }
            "--fault" | "--kernel-read" | "--code-write" | "--bad-magic" | "--truncated"
            | "--oversized" => modes.push(args[index].as_str()),
            option => return Err(format!("unknown user-elf option {option}")),
        }
        index += 1;
    }
    let output = output.ok_or("usage: cargo xtask user-elf --output PATH [--fault|--kernel-read|--code-write|--bad-magic|--truncated|--oversized]")?;
    if let Some(parent) = output
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        fs::create_dir_all(parent)
            .map_err(|error| format!("creating output directory: {error}"))?;
    }
    let bytes = user_elf(&modes);
    fs::write(&output, &bytes).map_err(|error| format!("writing {}: {error}", output.display()))?;
    println!("User ELF: {} ({} bytes)", output.display(), bytes.len());
    Ok(())
}

#[derive(Default)]
struct Options {
    accel: Option<String>,
    headless: bool,
    timeout: Option<u64>,
    nic: String,
    no_audio: bool,
    memory: String,
}
fn parse_options(args: Vec<String>) -> Result<Options, String> {
    let mut o = Options {
        nic: "virtio".into(),
        memory: "4G".into(),
        ..Options::default()
    };
    let mut i = 0;
    while i < args.len() {
        let value = |i: &mut usize, name: &str| -> Result<String, String> {
            *i += 1;
            args.get(*i)
                .cloned()
                .ok_or_else(|| format!("{name} requires a value"))
        };
        match args[i].as_str() {
            "--accel" => o.accel = Some(value(&mut i, "--accel")?),
            "--headless" => o.headless = true,
            "--timeout" => {
                let seconds = value(&mut i, "--timeout")?
                    .parse()
                    .map_err(|_| "invalid --timeout".to_string())?;
                o.timeout = (seconds > 0).then_some(seconds);
            }
            "--nic" => o.nic = value(&mut i, "--nic")?,
            "--no-audio" => o.no_audio = true,
            "--memory" => o.memory = value(&mut i, "--memory")?,
            arg => return Err(format!("unknown option {arg}")),
        }
        i += 1;
    }
    if !["virtio", "e1000", "e1000e", "none"].contains(&o.nic.as_str()) {
        return Err("--nic must be virtio, e1000, e1000e, or none".into());
    }
    Ok(o)
}

fn run(args: Vec<String>, testing: bool) -> Result<(), String> {
    let o = parse_options(args)?;
    build_for_test(testing)?;
    let root = root()?;
    let (qemu, ovmf, docker) = find_qemu(&root)?;
    let accel = o.accel.unwrap_or_else(|| {
        if cfg!(windows) {
            "whpx".into()
        } else if kvm_available() {
            "kvm".into()
        } else {
            "tcg".into()
        }
    });
    if !["whpx", "kvm", "tcg"].contains(&accel.as_str()) {
        return Err("--accel must be whpx, kvm, or tcg".into());
    }
    let mut c = Command::new(&qemu);
    let docker_name = format!("aion-xtask-{}", std::process::id());
    if docker {
        let uid = command_output("id", &["-u"]);
        let gid = command_output("id", &["-g"]);
        let user = format!(
            "{}:{}",
            uid.unwrap_or_else(|| "65534".into()),
            gid.unwrap_or_else(|| "65534".into())
        );
        c.args([
            "run",
            "--rm",
            "-i",
            "--user",
            &user,
            "--name",
            &docker_name,
            "--network",
            "host",
            "--workdir",
            "/work",
            "--mount",
            &format!(
                "type=bind,source={},target=/work/build",
                root.join("build").display()
            ),
        ]);
        if accel == "kvm" {
            c.args(["--device", "/dev/kvm"]);
            if let Some(group) = command_output("stat", &["-c", "%g", "/dev/kvm"]) {
                c.args(["--group-add", &group]);
            }
        }
        c.arg("aion-qemu:local");
    }
    c.current_dir(&root);
    let accel = if accel == "whpx" {
        "whpx,kernel-irqchip=off"
    } else {
        &accel
    };
    let esp = "fat:rw:build/esp";
    let cpu = if accel == "kvm" { "host" } else { "max" };
    c.args([
        "-machine",
        "q35",
        "-accel",
        accel,
        "-cpu",
        cpu,
        "-smp",
        "4",
        "-m",
        &o.memory,
        "-no-reboot",
        "-device",
        "VGA,vgamem_mb=32,xres=1920,yres=1080",
        "-drive",
        &format!("if=pflash,format=raw,readonly=on,file={ovmf}"),
        "-drive",
        &format!("format=raw,file={esp}"),
        "-drive",
        "file=build/data.img,if=none,id=data,format=raw",
        "-device",
        "virtio-blk-pci,drive=data",
        "-device",
        "virtio-tablet-pci",
        "-serial",
        "stdio",
        "-device",
        "isa-debug-exit,iobase=0xf4,iosize=0x04",
    ]);
    if o.headless || testing || docker {
        c.args(["-display", "none"]);
    } else {
        // Reacquire guest input automatically when the pointer returns to QEMU,
        // and keep the host cursor visible while the tablet is in use.
        c.args(["-display", "gtk,grab-on-hover=on,show-cursor=on"]);
    }
    if o.nic != "none" {
        c.args([
            "-netdev",
            "user,id=n0,hostfwd=tcp::7777-:7777",
            "-device",
            match o.nic.as_str() {
                "e1000" => "e1000,netdev=n0",
                "e1000e" => "e1000e,netdev=n0",
                _ => "virtio-net-pci,netdev=n0",
            },
        ]);
    }
    // COM2 carries VoiceOS's MCP traffic. AION_MCP_CHARDEV overrides the
    // backend (it must keep id=mcp), e.g. for a UDP transport.
    let mcp_chardev = env::var("AION_MCP_CHARDEV").unwrap_or_else(|_| {
        "socket,id=mcp,host=127.0.0.1,port=7778,server=on,wait=off,nodelay=on".into()
    });
    c.args([
        "-chardev",
        mcp_chardev.as_str(),
        "-device",
        "isa-serial,chardev=mcp",
    ]);
    if !o.no_audio {
        if cfg!(windows) {
            c.args(["-audiodev", "dsound,id=a0,in.voices=1,out.voices=1"]);
        } else if docker {
            c.args(["-audiodev", "wav,id=a0,path=/tmp/aion-audio.wav"]);
        } else {
            let backend = audio_backend(&root, &qemu, docker);
            c.args(["-audiodev", &format!("{backend},id=a0")]);
        }
        c.args(["-device", "intel-hda", "-device", "hda-duplex,audiodev=a0"]);
    }
    if !testing {
        return execute_logged(c, root, o.timeout, docker, &docker_name);
    }
    c.stdout(Stdio::piped()).stderr(Stdio::inherit());
    let mut child = c.spawn().map_err(|e| format!("starting QEMU: {e}"))?;
    let (tx, rx) = mpsc::channel();
    let stdout = child.stdout.take().ok_or("QEMU stdout unavailable")?;
    thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            let _ = tx.send(line);
        }
    });
    let start = Instant::now();
    let timeout = Duration::from_secs(o.timeout.unwrap_or(30));
    let mut lines = Vec::<String>::new();
    let mut found = Vec::<String>::new();
    let mut services = Vec::<String>::new();
    while start.elapsed() < timeout {
        if let Ok(line) = rx.recv_timeout(Duration::from_millis(100)) {
            println!("{line}");
            for marker in MARKERS {
                if line.contains(marker) && !found.contains(&marker.to_string()) {
                    found.push(marker.to_string());
                }
            }
            if let Some((_, name)) = line.split_once("SVC_READY name=") {
                let name = name
                    .split_whitespace()
                    .next()
                    .unwrap_or_default()
                    .to_owned();
                if SERVICES.contains(&name.as_str()) && !services.contains(&name) {
                    services.push(name);
                }
            }
            lines.push(line);
        }
        if child.try_wait().map_err(|e| e.to_string())?.is_some() {
            break;
        }
    }
    let status = child.try_wait().map_err(|e| e.to_string())?;
    if status.is_none() {
        let _ = child.kill();
        if docker {
            stop_docker(&docker_name);
        }
    }
    let exit_status = status.or_else(|| child.wait().ok());
    let _ = fs::write(root.join("build/serial.log"), lines.join("\n"));
    let required = MARKERS.iter().all(|m| found.iter().any(|f| f == m));
    println!("\nMarker                Result");
    for marker in MARKERS {
        println!(
            "{marker:<22}{}",
            if found.iter().any(|f| f == marker) {
                "PASS"
            } else {
                "FAIL"
            }
        );
    }
    for service in SERVICES {
        println!(
            "SVC_READY {service:<16}{}",
            if services.iter().any(|s| s == service) {
                "PASS"
            } else {
                "FAIL"
            }
        );
    }
    for marker in LATER_MARKERS {
        let present = lines.iter().any(|line| line.contains(marker));
        println!("{marker:<22}{}", if present { "PASS" } else { "PENDING" });
    }
    let debug_exit = exit_status.is_some_and(|s| s.code() == Some(33));
    println!(
        "isa-debug-exit        {}",
        if debug_exit { "PASS" } else { "FAIL" }
    );
    if required && services.len() == SERVICES.len() && debug_exit {
        Ok(())
    } else {
        Err(format!(
            "QEMU boot did not report all markers ({} lines captured)",
            lines.len()
        ))
    }
}

fn execute_logged(
    mut command: Command,
    root: PathBuf,
    timeout_seconds: Option<u64>,
    docker: bool,
    docker_name: &str,
) -> Result<(), String> {
    command
        .stdin(Stdio::inherit())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit());
    let mut child = command
        .spawn()
        .map_err(|error| format!("starting QEMU: {error}"))?;
    let stdout = child.stdout.take().ok_or("QEMU stdout unavailable")?;
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            let _ = tx.send(line);
        }
    });
    let mut log = fs::File::create(root.join("build/serial.log"))
        .map_err(|error| format!("creating serial log: {error}"))?;
    let start = Instant::now();
    loop {
        if let Ok(line) = rx.recv_timeout(Duration::from_millis(100)) {
            println!("{line}");
            let _ = writeln!(log, "{line}");
            let _ = log.flush();
        }
        if let Some(status) = child.try_wait().map_err(|error| error.to_string())? {
            return if status.success() {
                Ok(())
            } else {
                Err(format!("QEMU exited {status}"))
            };
        }
        if timeout_seconds.is_some_and(|seconds| start.elapsed() >= Duration::from_secs(seconds)) {
            let _ = child.kill();
            let _ = child.wait();
            if docker {
                stop_docker(docker_name);
            }
            return Ok(());
        }
    }
}

fn stop_docker(name: &str) {
    let _ = Command::new("docker")
        .args(["stop", name])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

fn command_output(program: &str, args: &[&str]) -> Option<String> {
    Command::new(program)
        .args(args)
        .output()
        .ok()
        .filter(|output| output.status.success())
        .and_then(|output| String::from_utf8(output.stdout).ok())
        .map(|value| value.trim().to_owned())
}

fn kvm_available() -> bool {
    #[cfg(target_os = "linux")]
    {
        fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open("/dev/kvm")
            .is_ok()
    }
    #[cfg(not(target_os = "linux"))]
    {
        false
    }
}

fn audio_backend(root: &Path, qemu: &str, docker: bool) -> &'static str {
    let output = if docker {
        Command::new(qemu)
            .args(["run", "--rm", "aion-qemu:local", "-audiodev", "help"])
            .current_dir(root)
            .output()
    } else {
        Command::new(qemu).args(["-audiodev", "help"]).output()
    };
    let Ok(output) = output else { return "wav" };
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    if text.contains("pipewire")
        && env::var_os("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .is_some_and(|dir| dir.join("pipewire-0").exists())
    {
        return "pipewire";
    }
    if text.contains("pa")
        && (env::var_os("PULSE_SERVER").is_some()
            || env::var_os("XDG_RUNTIME_DIR")
                .map(PathBuf::from)
                .is_some_and(|dir| dir.join("pulse/native").exists()))
    {
        return "pa";
    }
    "wav"
}

fn find_qemu(root: &Path) -> Result<(String, String, bool), String> {
    if cfg!(windows) {
        let qemu = env::var("AION_QEMU")
            .ok()
            .or_else(|| {
                [
                    r"C:\Program Files\qemu\qemu-system-x86_64.exe",
                    r"C:\msys64\ucrt64\bin\qemu-system-x86_64.exe",
                    r"C:\msys64\mingw64\bin\qemu-system-x86_64.exe",
                ]
                .iter()
                .find(|p| Path::new(p).exists())
                .map(|s| s.to_string())
            })
            .unwrap_or_else(|| "qemu-system-x86_64.exe".into());
        let dir = Path::new(&qemu)
            .parent()
            .unwrap_or(Path::new(r"C:\Program Files\qemu"));
        let ovmf = env::var("AION_OVMF_CODE")
            .ok()
            .or_else(|| {
                [
                    dir.join("share/edk2-x86_64-code.fd"),
                    dir.join("../share/qemu/edk2-x86_64-code.fd"),
                ]
                .iter()
                .find(|p| p.exists())
                .map(|p| p.to_string_lossy().into_owned())
            })
            .ok_or("OVMF missing; set AION_OVMF_CODE")?;
        Ok((qemu, ovmf, false))
    } else if let Some(qemu) = find_program("qemu-system-x86_64") {
        let ovmf = [
            "/usr/share/edk2/x64/OVMF_CODE.4m.fd",
            "/usr/share/edk2/x64/OVMF_CODE.fd",
            "/usr/share/qemu/edk2-x86_64-code.fd",
            "/usr/share/OVMF/OVMF_CODE.fd",
        ]
        .iter()
        .find(|p| Path::new(p).exists())
        .map(|s| s.to_string())
        .ok_or("OVMF not found (install edk2-ovmf)")?;
        Ok((qemu, ovmf, false))
    } else if find_program("docker").is_some() {
        let _ = root;
        Ok((
            "docker".into(),
            "/usr/share/qemu/edk2-x86_64-code.fd".into(),
            true,
        ))
    } else {
        Err("QEMU not found. Install host QEMU or Docker image aion-qemu:local".into())
    }
}
fn find_program(program: &str) -> Option<String> {
    Command::new(if cfg!(windows) { "where" } else { "which" })
        .arg(program)
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .and_then(|s| s.lines().next().map(str::to_owned))
}

fn check() -> Result<(), String> {
    cargo(&["fmt", "--all", "--", "--check"])?;
    let root = root()?;
    let host_manifest = root.join("host/Cargo.toml");
    cargo(&[
        "fmt",
        "--manifest-path",
        host_manifest.to_str().ok_or("invalid host manifest path")?,
        "--all",
        "--",
        "--check",
    ])?;
    cargo(&[
        "clippy",
        "--manifest-path",
        host_manifest.to_str().ok_or("invalid host manifest path")?,
        "--workspace",
        "--all-targets",
    ])?;
    for entry in fs::read_dir(root.join("crates")).map_err(|e| e.to_string())? {
        let manifest = entry.map_err(|e| e.to_string())?.path().join("Cargo.toml");
        if manifest.is_file()
            && manifest
                .parent()
                .is_some_and(|p| p.join("src/lib.rs").is_file())
        {
            let manifest = manifest.to_str().ok_or("invalid crate path")?;
            cargo(&["clippy", "--manifest-path", manifest, "--lib", "--tests"])?;
            cargo(&["test", "--manifest-path", manifest])?;
        }
    }
    build()
}
