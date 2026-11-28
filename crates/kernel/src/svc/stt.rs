//! Offline command recognition and on-screen keyword training.
use aion_abi::{Event, EventBus, ListenState, Service};
use aion_ml::{
    keywords::{self, Spotter},
    templates,
};
use alloc::{boxed::Box, format, string::String, vec::Vec};
use core::fmt::Write;

const TRAIN_WORDS: [&str; 12] = [
    "open", "notes", "files", "volume", "up", "down", "mute", "status", "aion", "yes", "no", "help",
];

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
        confirm_pending: None,
    }))
}

struct KeywordStt {
    spotter: Spotter,
    template_count: usize,
    /// (word list, next index); a single-word training session has one item.
    training: Option<(Vec<&'static str>, usize)>,
    wake_pending: bool,
    confirm_pending: Option<u64>,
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
            bus.publish(Event::Notify {
                title: "Training".into(),
                body: format!("Saved {}", word.to_ascii_uppercase()),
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
            "volume" | "up" | "louder" => "volume up",
            "down" | "quieter" => "volume down",
            "status" => "aion status",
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
    fn poll(&mut self, _now_ns: u64, _bus: &mut dyn EventBus) {}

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
            if word == "aion" {
                self.wake_pending = true;
                bus.publish(Event::Listening(ListenState::Listening));
                return None;
            }
            if self.wake_pending {
                self.wake_pending = false;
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
