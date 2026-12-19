//! Structures and serialization/deserialization for puzzle twist notation and
//! log files.

use std::str::FromStr;

mod proxy;
pub mod schema;
pub mod verify;

pub use proxy::KdlProxy;
pub use schema::latest::*;
pub use schema::{Error, MAGIC_STRING, deserialize};

#[cfg(test)]
mod tests {
    use hypuz_core::Timestamp;
    use hypuz_core::prelude::*;
    use itertools::Itertools;

    use crate::schema::latest::*;

    #[test]
    fn test_puzzle_log_export() {
        let log_file = LogFile {
            program: Some(Program {
                name: Some("Hyperspeedcube".to_string()),
                version: Some("2.0.0-pre.15".to_string()),
            }),
            solves: vec![Solve {
                replay: Some(false),
                puzzle: LogPuzzle {
                    id: "ft_cube:3".to_string(),
                    version: "1.0.0".to_string(),
                },
                solved: true,
                duration: Some(5 * 60 * 1000),
                scramble: Some(Scramble {
                    version: 1,
                    ty: ScrambleType::Partial(3),
                    time: Some(Timestamp::now()),
                    seed: Some("abc".to_string()),
                    twists: "R U L'".to_string(),
                    drand_round_v1: None,
                }),
                log: vec![
                    LogEvent::Scramble {
                        time: Some(Timestamp::now()),
                    },
                    LogEvent::Twists("L U' R'".to_string()),
                    LogEvent::EndSolve {
                        time: Some(Timestamp::now()),
                        duration: Some(3000),
                    },
                    LogEvent::EndSession {
                        time: Some(Timestamp::now()),
                    },
                ],
                tsa_signature_v1: None,
                tsa_signature_v2: None,
                tsa_signature_v3: None,
                tsa_signature_v4: None,
            }],
        };
        std::thread::sleep(std::time::Duration::from_millis(10)); // force timestamp to change
        let serialized = log_file.serialize();
        println!("{serialized}");
        std::thread::sleep(std::time::Duration::from_millis(10)); // force timestamp to change
        let (deserialized, _warnings) = crate::deserialize(&serialized).unwrap();
        assert_eq!(log_file, deserialized);

        assert_eq!(
            log_file.solves[0].digest_v3_events().collect_vec(),
            log_file.solves[0].log[0..3].iter().collect_vec(),
        );
    }
}
