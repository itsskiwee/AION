//! Offline command recognition service.
use aion_abi::{Event, EventBus, Service};
use aion_ml::{
    keywords::{self, Spotter},
    templates,
};
use alloc::{boxed::Box, string::String};
use core::fmt::Write;

pub fn create() -> Option<Box<dyn Service>> {
    let mut spotter = Spotter::new();
    for (word, pcm) in templates::TEMPLATES {
        if let Some(&word) = keywords::VOCABULARY.iter().find(|&&known| known == *word) {
            spotter.add_template(word, pcm);
        }
    }
    Some(Box::new(KeywordStt {
        spotter,
        recording: None,
    }))
}

struct KeywordStt {
    spotter: Spotter,
    recording: Option<&'static str>,
}
impl Service for KeywordStt {
    fn name(&self) -> &'static str {
        "stt"
    }
    fn poll(&mut self, _now_ns: u64, _bus: &mut dyn EventBus) {}
    fn on_event(&mut self, event: &Event, bus: &mut dyn EventBus) {
        if let Event::PaletteText(text) = event {
            if let Some(word) = text.strip_prefix("record ") {
                self.recording = keywords::VOCABULARY
                    .iter()
                    .copied()
                    .find(|&known| known == word.trim());
                return;
            }
        }
        let Event::Utterance(pcm) = event else {
            return;
        };
        if let Some(word) = self.recording.take() {
            let mut log = crate::SerialWriter;
            let _ = write!(
                log,
                "AION: TEMPLATE word={} samples={} pcm=",
                word,
                pcm.len()
            );
            for sample in pcm {
                let _ = write!(log, "{:04x}", *sample as u16);
            }
            let _ = writeln!(log);
            return;
        }
        let result = if self.spotter.has_templates() {
            self.spotter.spot(pcm)
        } else {
            keywords::spot(pcm)
        };
        let Some((word, score)) = result else {
            return;
        };
        let text = String::from(word);
        let mut log = crate::SerialWriter;
        let _ = writeln!(
            log,
            "AION: STT engine=keywords text=\"{}\" score={:.2}",
            text, score
        );
        bus.publish(Event::Transcript {
            text,
            is_final: true,
        });
    }
}
