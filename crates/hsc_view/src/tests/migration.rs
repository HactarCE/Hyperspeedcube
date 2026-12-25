use std::any::Any;

use hyperpuzzle::euclid::JumblingProductPuzzleState;

use crate::PuzzleSimulation;

/// Test twist migration between HSC 2.0.0-zeta.12 and 2.0.0-zeta.13.
fn test_zeta12_twist_migration(
    original_log_file: &str,
    expected_migrated_twists: &str,
    require_exact: bool,
) -> eyre::Result {
    // Use a fresh catalog so we can test the logger. TODO: implement better
    // logging so we can just filter the lines from the shared catalog instead.
    let catalog = hyperpuzzle::build_standard_catalog(false);
    catalog.logger.clear();

    let (log_file, _warnings) = hsc_log::deserialize(original_log_file)?;
    let solve = &log_file.solves[0];
    let puzzle_id = solve.puzzle.id.parse()?;
    let sim = PuzzleSimulation::deserialize(&catalog.build_blocking(&puzzle_id)?, &solve)?;

    if require_exact {
        assert_eq!(
            sim.serialize(false).log,
            vec![hsc_log::LogEvent::Twists(
                expected_migrated_twists.to_string()
            )],
        );
    } else {
        // The migrated twists might not be identical to the twists produced by the
        // same clicks in the updated version, but they should have equivalent
        // effect on the puzzle.
        let features = hypuz_notation::Features::MAXIMAL;
        let actual =
            hypuz_notation::parse_notation(unwrap_twists(&sim.serialize(false).log[0]), features)
                .unwrap();
        let expected = hypuz_notation::parse_notation(expected_migrated_twists, features).unwrap();
        let puzzle_state: &JumblingProductPuzzleState = (sim.puzzle() as &dyn Any).downcast_ref().unwrap();
        for (actual, expected) in itertools::zip_eq(actual, expected) {
            assert!(
                puzzle_state.twist_eq(actual.as_move().unwrap(), expected.as_move().unwrap())?,
                "twists {actual} and {expected} are not equivalent",
            );
        }
    }

    assert_eq!(*catalog.logger.lines(), vec![]);

    Ok(())
}

fn unwrap_twists(ev: &hsc_log::LogEvent) -> &str {
    match ev {
        hsc_log::LogEvent::Twists(twists) => twists,
        _ => panic!("expected twists; got {ev:?}"),
    }
}

/// - old notation: `O D F BR BL` for facets and `R L B U I` for vertices
/// - new notation: `A B C D E` for facets and `βA βB βC βD βE` for facets
#[test]
fn test_zeta12_twist_migration_for_simplex() -> eyre::Result {
    const ORIGINAL_LOG_FILE: &str = r#"
// Hyperspeedcube puzzle log
version 2
program name=Hyperspeedcube version="2.0.0-zeta.12"
solve {
    replay #false
    puzzle id=ft_4_simplex_a:1 version="1.0.0"
    duration 83043
    log {
        twists "D_O F_D BL_D BR_D R_L_B_U L_R_B_U B_R_L U_I I_R_L O_D_F_BL"
    }
}
"#;

    const EXPECTED_MIGRATED_TWISTS: &str = "D_E C_D A_D B_D βA_E βB_E βC_D_E βD_βE βE_C_D E_B'";

    test_zeta12_twist_migration(ORIGINAL_LOG_FILE, EXPECTED_MIGRATED_TWISTS, true)
}

/// no change
#[test]
fn test_zeta12_twist_migration_for_cube_ft() -> eyre::Result {
    const ORIGINAL_LOG_FILE: &str = r#"
// Hyperspeedcube puzzle log
version 2
program name=Hyperspeedcube version="2.0.0-zeta.12"
solve {
    replay #false
    puzzle id=ft_cube:4 version="1.0.1"
    duration 8120
    log {
        twists "F' 2F' 3R' {2,4}U'"
    }
}
"#;

    const EXPECTED_MIGRATED_TWISTS: &str = "F' 2F' 3R' {2,4}U'";

    test_zeta12_twist_migration(ORIGINAL_LOG_FILE, EXPECTED_MIGRATED_TWISTS, true)
}

/// no change
#[test]
fn test_zeta12_twist_migration_for_hypercube_ft() -> eyre::Result {
    const ORIGINAL_LOG_FILE: &str = r#"
// Hyperspeedcube puzzle log
version 2
program name=Hyperspeedcube version="2.0.0-zeta.12"
solve {
    replay #false
    puzzle id=ft_hypercube:3 version="1.0.1"
    duration 12584
    log {
        twists "ID IDB ILDB"
    }
}
"#;

    const EXPECTED_MIGRATED_TWISTS: &str = "ID IDB ILDB";

    test_zeta12_twist_migration(ORIGINAL_LOG_FILE, EXPECTED_MIGRATED_TWISTS, true)
}

/// - old notation: `ε η` for factor prefixes and `ψ ω` for vertex opposite a facet
/// - new notation: `a b` for factor prefixes and two facet letters for vertices
#[test]
fn test_zeta12_twist_migration_for_triminx_x_shallow_triangle() -> eyre::Result {
    const ORIGINAL_LOG_FILE: &str = r#"
// Hyperspeedcube puzzle log
version 2
program name=Hyperspeedcube version="2.0.0-zeta.12"
solve {
    replay #false
    puzzle id=ft_polygonal_duoprism_3_minx:3,3,3 version="1.0.1"
    duration 124947
    log {
        twists "εC_ηA εC_ηA_ηB εC_εB ωA_ηA ωA_ηA_ηB ωA_εB ηC_εC ηC_ηB ηC_εB_εC ψA_εC ψA_ηB ψA_εB_εC"
    }
}
"#;

    const EXPECTED_MIGRATED_TWISTS: &str =
        "aC_bA aC_bA_bB aC_aB aBC_bA aBC_bA_bB aBC_aB bC_aC bC_bB bC_aB_aC bBC_aC bBC_bB bBC_aB_aC";

    test_zeta12_twist_migration(ORIGINAL_LOG_FILE, EXPECTED_MIGRATED_TWISTS, false)
}

/// - old notation: `ε η` for factor prefixes
/// - new notation: `a b` for factor prefixes
#[test]
fn test_zeta12_twist_migration_for_5_x_6() -> eyre::Result {
    const ORIGINAL_LOG_FILE: &str = r#"
// Hyperspeedcube puzzle log
version 2
program name=Hyperspeedcube version="2.0.0-zeta.12"
solve {
    replay #false
    puzzle id=ft_polygonal_duoprism:5,6,3,4 version="1.0.1"
    duration 123468
    log {
        twists "εD_ηA εC_ηA_ηB εA_εB ηD_ηC {1-2}ηE_εA 2ηC_εA_εE"
    }
}
"#;

    const EXPECTED_MIGRATED_TWISTS: &str = "aD_bA aC_bA_bB aA_aB bD_bC 1-2bE_aC_aD' 2bC_aC'";

    test_zeta12_twist_migration(ORIGINAL_LOG_FILE, EXPECTED_MIGRATED_TWISTS, false)
}

/// - old notation: `F` prefix for polygon edges, `U D` for line ends
/// - new notation: `a b` for factor prefixes
#[test]
fn test_zeta12_twist_migration_for_5_x_line() -> eyre::Result {
    const ORIGINAL_LOG_FILE: &str = r#"
// Hyperspeedcube puzzle log
version 2
program name=Hyperspeedcube version="2.0.0-zeta.12"
solve {
    replay #false
    puzzle id=ft_polygonal_prism:5,4,5 version="1.0.1"
    duration 34817
    log {
        twists "FD' 2FC' {1-2}FB' {2-3,5}U' D D"
    }
}
"#;

    const EXPECTED_MIGRATED_TWISTS: &str = "aD' 2aC' 1-2aB' {2..3,5}bA' bB bB";

    test_zeta12_twist_migration(ORIGINAL_LOG_FILE, EXPECTED_MIGRATED_TWISTS, true)
}

/// - old notation: `F` prefix for polygon edges, `V` prefix for polygon vertices, `U D` for line ends
/// - new notation: `a b` for factor prefixes
#[test]
fn test_zeta12_twist_migration_for_triminx_x_line() -> eyre::Result {
    const ORIGINAL_LOG_FILE: &str = r#"
// Hyperspeedcube puzzle log
version 2
program name=Hyperspeedcube version="2.0.0-zeta.12"
solve {
    replay #false
    puzzle id=ft_triminx_prism:5,2 version="1.0.1"
    duration 53204
    log {
        twists "FB' 2FB' {3-4}FC' {2,5}VA' U' D FA"
    }
}
"#;

    const EXPECTED_MIGRATED_TWISTS: &str = "aB' 2aB' 3-4aC' {2,5}aBC' bA' bB aA";

    test_zeta12_twist_migration(ORIGINAL_LOG_FILE, EXPECTED_MIGRATED_TWISTS, true)
}
