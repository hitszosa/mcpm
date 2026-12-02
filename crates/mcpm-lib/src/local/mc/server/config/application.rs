//! Shared Minecraft option boundaries for import and prepared command-line port context.

use anyhow::Result;
use std::{num::NonZeroU16, ops::Range};

/// Command-line game port evidence, without consulting server.properties or guessing defaults.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "kind", content = "port", rename_all = "snake_case")]
pub enum ArgumentPort {
    Specified(NonZeroU16),
    NotSpecified,
    #[default]
    Unknown,
}

/// Inspects the three original application regions before Java argv is flattened.
pub(in crate::local::mc::server) fn argument_port(
    launch: &[String],
    configured: Option<u16>,
    conf: &[String],
) -> ArgumentPort {
    let mut result = ArgumentPort::NotSpecified;
    let mut observe = |port: Option<NonZeroU16>| {
        result = match (result, port) {
            (ArgumentPort::NotSpecified, Some(port)) => ArgumentPort::Specified(port),
            _ => ArgumentPort::Unknown,
        };
    };
    for (index, arguments) in [launch, conf].into_iter().enumerate() {
        if index == 1
            && let Some(port) = configured
        {
            observe(NonZeroU16::new(port));
        }
        if !scan(arguments, |setting| {
            if setting.field == "server.port" {
                observe(
                    setting
                        .value
                        .filter(|value| value.bytes().all(|byte| byte.is_ascii_digit()))
                        .and_then(|value| value.parse().ok()),
                );
            }
        }) {
            return ArgumentPort::Unknown;
        }
    }
    result
}

/// Returns tunable options only when every application operand boundary is known.
/// Unknown grammars remain an intact fixed argv region rather than being guessed.
pub(super) fn settings(arguments: &[String]) -> Result<Option<Vec<Setting<'_>>>> {
    let mut result = Vec::new();
    let known = scan(arguments, |setting| result.push(setting));
    Ok(known.then_some(result))
}

/// Visits tunable settings without allocating; unrelated operands are consumed intact.
fn scan<'a>(arguments: &'a [String], mut visit: impl FnMut(Setting<'a>)) -> bool {
    let mut index = 0;
    while let Some(argument) = arguments.get(index) {
        let start = index;
        let (name, inline) = argument
            .split_once('=')
            .map_or((argument.as_str(), None), |(key, value)| (key, Some(value)));
        let field = match name {
            "nogui" | "--nogui" if inline.is_none() => Some("server.nogui"),
            "--port" => Some("server.port"),
            "--world" => Some("server.world"),
            _ => None,
        };
        let operand = matches!(
            name,
            "--port"
                | "--world"
                | "--universe"
                | "--config"
                | "-c"
                | "--owner"
                | "--singleplayer"
                | "--serverId"
                | "--server-id"
                | "--pidFile"
                | "--launchTarget"
        ) || name.starts_with("--fml.");
        let flag = matches!(
            name,
            "nogui"
                | "--nogui"
                | "--demo"
                | "--bonusChest"
                | "--forceUpgrade"
                | "--eraseCache"
                | "--recreateRegionFiles"
                | "--safeMode"
                | "--initSettings"
                | "--help"
                | "--jfrProfile"
        );
        if !(operand || flag && inline.is_none()) {
            return false;
        }
        let value = if operand {
            Some(if let Some(value) = inline {
                value
            } else {
                index += 1;
                let Some(value) = arguments.get(index) else {
                    return false;
                };
                value.as_str()
            })
        } else {
            None
        };
        index += 1;
        if let Some(field) = field {
            visit(Setting {
                range: start..index,
                field,
                value,
            });
        }
    }
    true
}

/// A tunable option and its exact source span, excluding operands of unrelated options.
pub(super) struct Setting<'a> {
    pub range: Range<usize>,
    pub field: &'static str,
    pub value: Option<&'a str>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn port_evidence_requires_known_boundaries_and_a_single_nonzero_value() {
        let args = |values: &[&str]| values.iter().map(|value| (*value).into()).collect::<Vec<_>>();
        let port = ArgumentPort::Specified(NonZeroU16::new(25566).unwrap());
        for (launch, configured, conf, expected) in [
            (vec![], None, vec![], ArgumentPort::NotSpecified),
            (vec![], Some(25566), vec![], port),
            (vec!["--port=25566"], None, vec![], port),
            (vec![], None, vec!["--port", "25566"], port),
            (vec!["--port", "25566"], Some(25566), vec![], ArgumentPort::Unknown),
            (vec!["--port=25566", "--port=25566"], None, vec![], ArgumentPort::Unknown),
            (vec!["--port=25566"], None, vec!["--port=25566"], ArgumentPort::Unknown),
            (vec!["--port=25565", "--port=25566"], None, vec![], ArgumentPort::Unknown),
            (vec!["--port", "25565"], Some(25566), vec![], ArgumentPort::Unknown),
            (vec![], Some(0), vec![], ArgumentPort::Unknown),
            (vec!["--port=0"], None, vec![], ArgumentPort::Unknown),
            (vec!["--port=65536"], None, vec![], ArgumentPort::Unknown),
            (vec!["--port", "bad"], None, vec![], ArgumentPort::Unknown),
            (vec!["--port"], None, vec![], ArgumentPort::Unknown),
            (vec!["--port=-1"], None, vec![], ArgumentPort::Unknown),
            (vec!["--port=+25565"], None, vec![], ArgumentPort::Unknown),
            (vec!["--mod-option", "--port", "25566"], None, vec![], ArgumentPort::Unknown),
            (vec!["--world", "--port", "nogui"], None, vec![], ArgumentPort::NotSpecified),
            (vec!["--config", "--port", "-c", "--port"], None, vec![], ArgumentPort::NotSpecified),
            (vec!["--fml.mcVersion", "--port"], None, vec![], ArgumentPort::NotSpecified),
            (vec!["--config=--port", "-c=--port"], Some(25566), vec![], port),
            (vec![], Some(25566), vec!["--universe"], ArgumentPort::Unknown),
        ] {
            assert_eq!(argument_port(&args(&launch), configured, &args(&conf)), expected);
        }
        assert_eq!(ArgumentPort::default(), ArgumentPort::Unknown);
        let operands = args(&["-c", "--port", "--port", "25566"]);
        let extracted = settings(&operands).unwrap().unwrap();
        assert_eq!(extracted.len(), 1);
        assert_eq!(extracted[0].range, 2..4);
    }
}
