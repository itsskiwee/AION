//! Offline command recognition and on-screen keyword training.
use aion_abi::{Event, EventBus, ListenState, Service};
use aion_ml::{
    keywords::{self, Spotter},
    templates,
};
use alloc::{boxed::Box, format, string::String, vec::Vec};
use core::fmt::Write;
use core::sync::atomic::{AtomicBool, Ordering};

const TRAIN_WORDS: [&str; 23] = [
    "aion",
    "ion",
    "open",
    "notes",
    "files",
    "clock",
    "monitor",
    "settings",
    "volume",
    "up",
    "down",
    "louder",
    "quieter",
    "mute",
    "status",
    "network",
    "browser",
    "calculator",
    "terminal",
    "yes",
    "no",
    "restart",
    "shutdown",
];
static TRAIN_REQUESTED: AtomicBool = AtomicBool::new(false);

pub fn request_training() {
    TRAIN_REQUESTED.store(true, Ordering::Release);
}

pub fn create() -> Option<Box<dyn Service>> {
    let mut spotter = Spotter::new();
    let mut count = 0;
    for (word, pcm) in templates::TEMPLATES {
        if let Some(&word) = keywords::VOCABULARY.iter().find(|&&known| known == *word) {
            if spotter.add_template(word, pcm) {
                count += 1;
            }
        }
    }
    Some(Box::new(KeywordStt {
        spotter,
        template_count: count,
        training: None,
        wake_pending: false,
        wake_pending_since_ns: None,
        confirm_pending: None,
        template_load_attempted: false,
    }))
}

struct KeywordStt {
    spotter: Spotter,
    template_count: usize,
    /// (word list, next index); a single-word training session has one item.
    training: Option<(Vec<&'static str>, usize)>,
    wake_pending: bool,
    wake_pending_since_ns: Option<u64>,
    confirm_pending: Option<u64>,
    template_load_attempted: bool,
}

impl KeywordStt {
    fn status(&self, bus: &mut dyn EventBus, latency_ms: Option<u64>) {
        let value = if let Some(ms) = latency_ms {
            format!("keywords {} templates, last {} ms", self.template_count, ms)
        } else {
            format!("keywords {} templates", self.template_count)
        };
        bus.publish(Event::Status { key: "stt", value });
    }

    fn prompt(&self, bus: &mut dyn EventBus) {
        if let Some((words, index)) = &self.training {
            if let Some(word) = words.get(*index) {
                bus.publish(Event::Notify {
                    title: "Training".into(),
                    body: format!(
                        "Say: {} ({}/{})",
                        word.to_ascii_uppercase(),
                        index + 1,
                        words.len()
                    ),
                });
            }
        }
    }

    fn begin_training(&mut self, words: Vec<&'static str>, bus: &mut dyn EventBus) {
        self.training = Some((words, 0));
        self.prompt(bus);
    }

    fn save_training(&mut self, pcm: &[i16], bus: &mut dyn EventBus) {
        let Some((words, index)) = self.training.as_mut() else {
            return;
        };
        let word = words[*index];
        if self.spotter.add_template(word, pcm) {
            self.template_count += 1;
            let stored = save_template(word, pcm).is_ok();
            let mut log = crate::SerialWriter;
            let _ = writeln!(
                log,
                "AION: TEMPLATE word={} samples={} saved={}",
                word,
                pcm.len(),
                u8::from(stored)
            );
            bus.publish(Event::Notify {
                title: "Training".into(),
                body: if stored {
                    format!("Saved {} to /DATA", word.to_ascii_uppercase())
                } else {
                    format!(
                        "{} trained for this session; /DATA unavailable",
                        word.to_ascii_uppercase()
                    )
                },
            });
            *index += 1;
            if *index >= words.len() {
                self.training = None;
            } else {
                self.prompt(bus);
            }
            self.status(bus, None);
        } else {
            bus.publish(Event::Notify {
                title: "Training".into(),
                body: format!("Couldn't save {}; say it again", word.to_ascii_uppercase()),
            });
            self.prompt(bus);
        }
    }

    fn phrase(word: &str) -> &'static str {
        match word {
            "open" | "notes" => "open notes",
            "files" => "open files",
            "clock" => "open clock",
            "monitor" => "open monitor",
            "settings" => "open settings",
            "volume" | "up" | "louder" => "volume up",
            "down" | "quieter" => "volume down",
            "status" => "aion status",
            "network" => "network status",
            other => keywords::VOCABULARY
                .iter()
                .copied()
                .find(|known| *known == other)
                .unwrap_or(""),
        }
    }
}

impl Service for KeywordStt {
    fn name(&self) -> &'static str {
        "stt"
    }
    fn poll(&mut self, now_ns: u64, bus: &mut dyn EventBus) {
        if !self.template_load_attempted {
            self.template_count += load_templates(&mut self.spotter);
            self.template_load_attempted = true;
            self.status(bus, None);
        }
        if TRAIN_REQUESTED.swap(false, Ordering::AcqRel) {
            self.wake_pending = false;
            self.wake_pending_since_ns = None;
            self.begin_training(TRAIN_WORDS.iter().copied().collect(), bus);
        }
        if self
            .wake_pending_since_ns
            .is_some_and(|started| now_ns.saturating_sub(started) > 10_000_000_000)
        {
            self.wake_pending = false;
            self.wake_pending_since_ns = None;
            bus.publish(Event::Listening(ListenState::Idle));
        }
    }

    fn on_event(&mut self, event: &Event, bus: &mut dyn EventBus) {
        if let Event::ToolFinished { result, .. } = event {
            if let Some(aion_abi::Card::Confirm { call_id, .. }) = &result.card {
                self.confirm_pending = Some(*call_id);
            }
        }
        if let Event::PaletteText(text) = event {
            if text == "train" {
                self.begin_training(TRAIN_WORDS.iter().copied().collect(), bus);
                return;
            }
            if let Some(word) = text.strip_prefix("train ") {
                if let Some(word) = TRAIN_WORDS
                    .iter()
                    .copied()
                    .find(|known| *known == word.trim())
                {
                    self.begin_training(alloc::vec![word], bus);
                } else {
                    bus.publish(Event::Notify {
                        title: "Training".into(),
                        body: "Unknown training word".into(),
                    });
                }
                return;
            }
            // Retain the serial workflow alias for already established owners.
            if let Some(word) = text.strip_prefix("record ") {
                if let Some(word) = keywords::VOCABULARY
                    .iter()
                    .copied()
                    .find(|known| *known == word.trim())
                {
                    self.begin_training(alloc::vec![word], bus);
                }
                return;
            }
        }

        let Event::Utterance(pcm) = event else {
            return;
        };
        if self.training.is_some() {
            self.save_training(pcm, bus);
            bus.publish(Event::Listening(ListenState::Idle));
            return;
        }

        let started = crate::hal::now_ns();
        let recognized = self.spotter.spot(pcm);
        let latency = crate::hal::now_ns().saturating_sub(started) / 1_000_000;
        let was_wake_pending = self.wake_pending;
        let transcript = recognized.and_then(|(word, _)| {
            if word == "aion" || word == "ion" {
                self.wake_pending = true;
                self.wake_pending_since_ns = Some(crate::hal::now_ns());
                bus.publish(Event::Listening(ListenState::Listening));
                return None;
            }
            if self.wake_pending {
                self.wake_pending = false;
                self.wake_pending_since_ns = None;
            }
            let phrase = if was_wake_pending && word == "status" {
                "aion status"
            } else {
                Self::phrase(word)
            };
            if phrase.is_empty() {
                None
            } else {
                Some(String::from(phrase))
            }
        });
        if let Some(text) = transcript {
            let mut log = crate::SerialWriter;
            let _ = writeln!(log, "AION: STT engine=keywords text=\"{}\"", text);
            if text == "yes" || text == "no" {
                if let Some(call_id) = self.confirm_pending.take() {
                    bus.publish(Event::ConfirmAnswer {
                        call_id,
                        yes: text == "yes",
                    });
                } else {
                    bus.publish(Event::Transcript {
                        text,
                        is_final: true,
                    });
                }
            } else {
                bus.publish(Event::Transcript {
                    text,
                    is_final: true,
                });
            }
        }
        self.status(bus, Some(latency));
        if !self.wake_pending {
            bus.publish(Event::Listening(ListenState::Idle));
        }
    }
}

fn template_path(word: &str) -> String {
    format!("/DATA/VOICE/{word}.PCM")
}

fn save_template(word: &str, pcm: &[i16]) -> Result<(), String> {
    let _ = crate::desktop::fs::mkdir("/DATA/VOICE");
    let mut bytes = Vec::with_capacity(pcm.len() * 2);
    for sample in pcm {
        bytes.extend_from_slice(&sample.to_le_bytes());
    }
    crate::desktop::fs::write_file(&template_path(word), &bytes)
}

fn load_templates(spotter: &mut Spotter) -> usize {
    let mut loaded = 0;
    for word in TRAIN_WORDS {
        let Ok(bytes) = crate::desktop::fs::read_file(&template_path(word)) else {
            continue;
        };
        if bytes.len() < 320 || bytes.len() % 2 != 0 {
            continue;
        }
        let pcm: Vec<i16> = bytes
            .chunks_exact(2)
            .map(|sample| i16::from_le_bytes([sample[0], sample[1]]))
            .collect();
        if spotter.add_template(word, &pcm) {
            loaded += 1;
        }
    }
    loaded
}
