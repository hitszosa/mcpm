//! Gamerule argument grammar constructed from an explicit enumeration in the server's `help` output.

use super::{
    super::syntax::{ArgContext, ArgGrammar, Choice, Emphasis, Syntax},
    help_parser::parse_leading_enum,
};

/// Extracts an explicit `(ruleA | ruleB ...)` gamerule list from `help` arguments and builds
/// a structured [`Syntax`] with known boolean/integer rule value checking.
pub(super) fn from_help(arguments: &str) -> Option<Syntax> {
    let (rules, suffix) = parse_leading_enum(arguments)?;
    if !suffix.is_empty() && suffix.trim() != "<value>" {
        return None;
    }
    Some(Syntax::structured("<type> <value>", GameruleGrammar { rules }))
}

struct GameruleGrammar {
    rules: Vec<String>,
}

impl ArgGrammar for GameruleGrammar {
    fn evaluate<'a>(&'a self, ctx: &mut ArgContext<'a>) {
        let choices = self.rules.iter().map(|name| {
            let emphasis = if ValueType::for_rule(name).is_some() {
                Emphasis::Primary
            } else {
                Emphasis::Normal
            };
            Choice::new(name.as_str(), emphasis).space(true)
        });
        let Some(rule) = ctx.expect_enum(0, choices, "Unknown gamerule type") else {
            return;
        };
        match ValueType::for_rule(rule) {
            Some(ValueType::Boolean) => {
                if ctx.check_bool(1) {
                    ctx.forbid_extra_args(2);
                }
            }
            Some(ValueType::Integer) => {
                if ctx.check_i64(1) {
                    ctx.forbid_extra_args(2);
                }
            }
            // Unknown or mod-defined rules: accept arbitrary trailing arguments without diagnostics.
            None => {}
        }
    }
}

/// Only the supplied value types are known locally; defaults and server-specific bounds are not.
enum ValueType {
    Boolean,
    Integer,
}

impl ValueType {
    fn for_rule(name: &str) -> Option<Self> {
        match name {
            "fire_spread_radius_around_player"
            | "max_block_modifications"
            | "max_command_forks"
            | "max_command_sequence_length"
            | "max_entity_cramming"
            | "max_minecart_speed"
            | "max_snow_accumulation_height"
            | "players_nether_portal_creative_delay"
            | "players_nether_portal_default_delay"
            | "players_sleeping_percentage"
            | "random_tick_speed"
            | "respawn_radius"
            | "commandModificationBlockLimit"
            | "maxCommandChainLength"
            | "maxCommandForkCount"
            | "maxEntityCramming"
            | "minecartMaxSpeed"
            | "playersNetherPortalCreativeDelay"
            | "playersNetherPortalDefaultDelay"
            | "playersSleepingPercentage"
            | "randomTickSpeed"
            | "snowAccumulationHeight"
            | "spawnRadius" => Some(Self::Integer),
            "advance_time"
            | "advance_weather"
            | "allow_entering_nether_using_portals"
            | "block_drops"
            | "block_explosion_drop_decay"
            | "command_block_output"
            | "command_blocks_work"
            | "drowning_damage"
            | "elytra_movement_check"
            | "ender_pearls_vanish_on_death"
            | "entity_drops"
            | "fall_damage"
            | "fire_damage"
            | "forgive_dead_players"
            | "freeze_damage"
            | "global_sound_events"
            | "immediate_respawn"
            | "keep_inventory"
            | "lava_source_conversion"
            | "limited_crafting"
            | "locator_bar"
            | "log_admin_commands"
            | "mob_drops"
            | "mob_explosion_drop_decay"
            | "mob_griefing"
            | "natural_health_regeneration"
            | "player_movement_check"
            | "projectiles_can_break_blocks"
            | "pvp"
            | "raids"
            | "reduced_debug_info"
            | "send_command_feedback"
            | "show_advancement_messages"
            | "show_death_messages"
            | "spawn_mobs"
            | "spawn_monsters"
            | "spawn_patrols"
            | "spawn_phantoms"
            | "spawn_wandering_traders"
            | "spawn_wardens"
            | "spawner_blocks_work"
            | "spectators_generate_chunks"
            | "spread_vines"
            | "tnt_explodes"
            | "tnt_explosion_drop_decay"
            | "universal_anger"
            | "water_source_conversion"
            | "allowEnteringNetherUsingPortals"
            | "allowFireTicksAwayFromPlayer"
            | "announceAdvancements"
            | "blockExplosionDropDecay"
            | "commandBlockOutput"
            | "commandBlocksEnabled"
            | "disableElytraMovementCheck"
            | "disablePlayerMovementCheck"
            | "disableRaids"
            | "doDaylightCycle"
            | "doEntityDrops"
            | "doFireTick"
            | "doImmediateRespawn"
            | "doInsomnia"
            | "doLimitedCrafting"
            | "doMobLoot"
            | "doMobSpawning"
            | "doPatrolSpawning"
            | "doTileDrops"
            | "doTraderSpawning"
            | "doVinesSpread"
            | "doWardenSpawning"
            | "doWeatherCycle"
            | "drowningDamage"
            | "enderPearlsVanishOnDeath"
            | "fallDamage"
            | "fireDamage"
            | "forgiveDeadPlayers"
            | "freezeDamage"
            | "globalSoundEvents"
            | "keepInventory"
            | "lavaSourceConversion"
            | "locatorBar"
            | "logAdminCommands"
            | "mobExplosionDropDecay"
            | "mobGriefing"
            | "naturalRegeneration"
            | "projectilesCanBreakBlocks"
            | "reducedDebugInfo"
            | "sendCommandFeedback"
            | "showDeathMessages"
            | "spawnerBlocksEnabled"
            | "spawnMonsters"
            | "spectatorsGenerateChunks"
            | "tntExplodes"
            | "tntExplosionDropDecay"
            | "universalAnger"
            | "waterSourceConversion" => Some(Self::Boolean),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::display::server::attach::suggestions::syntax::TailInput;

    fn query<'a>(syntax: &'a Syntax, tail: &'a str) -> super::super::super::syntax::TailOutput<'a> {
        syntax.parse(TailInput {
            tail,
            cursor: Some(tail.len()),
        })
    }

    #[test]
    fn only_explicit_enumerations_activate() {
        for raw in [
            "(keepInventory | mod.rule)",
            " (keepInventory|mod.rule) <value> ",
        ] {
            let syntax = from_help(raw).unwrap();
            let out = query(&syntax, " ");
            let completion = out.completion.unwrap();
            let texts: Vec<_> = completion
                .candidates
                .iter()
                .map(|c| c.text.as_ref())
                .collect();
            assert_eq!(texts, ["keepInventory", "mod.rule"]);
        }
        for raw in [
            "<type> <value>",
            "(onlyOne)",
            "()",
            "(a |)",
            "(a || b)",
            "(a | b) [<value>]",
            "(a | b)<value>",
            "(a | b) <value> [extra]",
            "((a | b))",
            "(<a> | b)",
            "(a b | c)",
            "-> gamerule",
        ] {
            assert!(from_help(raw).is_none(), "{raw}");
        }
    }

    #[test]
    fn boolean_rules_offer_candidates_and_allow_in_progress_prefixes() {
        let syntax = from_help("(keepInventory | randomTickSpeed | mod.rule | 規則)").unwrap();
        assert!(query(&syntax, " kee").diagnostics.is_empty());
        assert!(!query(&syntax, " kee ").diagnostics.is_empty());
        assert!(!query(&syntax, " unknown").diagnostics.is_empty());
        assert!(!query(&syntax, " keep_inventory true").diagnostics.is_empty());
        assert!(query(&syntax, " mod.rule anything at all").diagnostics.is_empty());
        assert!(query(&syntax, " 規則 任意").diagnostics.is_empty());
        assert!(query(&syntax, " keepInventory").diagnostics.is_empty());

        let blank_val = query(&syntax, " keepInventory   ");
        assert!(blank_val.diagnostics.is_empty());
        assert_eq!(
            blank_val
                .completion
                .unwrap()
                .candidates
                .iter()
                .map(|c| c.text.as_ref())
                .collect::<Vec<_>>(),
            ["true", "false"]
        );

        let typing = query(&syntax, " keepInventory t");
        assert!(typing.diagnostics.is_empty());
        assert_eq!(
            typing
                .completion
                .unwrap()
                .candidates
                .iter()
                .map(|c| c.text.as_ref())
                .collect::<Vec<_>>(),
            ["true"]
        );

        assert!(!query(&syntax, " keepInventory t ").diagnostics.is_empty());

        let invalid = query(&syntax, " keepInventory wrong");
        assert_eq!(
            &" keepInventory wrong"[invalid.diagnostics[0].range.clone()],
            "wrong"
        );
        assert!(query(&syntax, " keepInventory true").diagnostics.is_empty());
        assert!(query(&syntax, " keepInventory false").diagnostics.is_empty());
        assert!(!query(&syntax, " keepInventory TRUE").diagnostics.is_empty());

        let extra = query(&syntax, " keepInventory true false");
        assert_eq!(
            &" keepInventory true false"[extra.diagnostics[0].range.clone()],
            "false"
        );
    }

    #[test]
    fn integers_use_i64_without_game_specific_ranges() {
        let syntax = from_help("(random_tick_speed | randomTickSpeed)").unwrap();
        for value in ["-", "-1", "9223372036854775807"] {
            assert!(
                query(&syntax, &format!(" randomTickSpeed {value}"))
                    .diagnostics
                    .is_empty(),
                "{value}"
            );
        }
        for tail in [
            " randomTickSpeed - ",
            " randomTickSpeed 1.5",
            " randomTickSpeed 1 2",
            " random_tick_speed 1.5",
        ] {
            assert!(!query(&syntax, tail).diagnostics.is_empty(), "{tail}");
        }
    }
}
