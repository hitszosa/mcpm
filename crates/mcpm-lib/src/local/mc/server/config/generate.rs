//! Native vanilla launch drafts using the same configuration template and validation as imports.

use anyhow::Result;

use super::{
    Arguments, ConfigurationDraft, ImportedSetting, ImportedValue, JavaEntry, LaunchConfig,
    Process, TemplateOptions, decode_conf, validate_pair,
};
use crate::local::mc::server::VANILLA_SERVER_JAR;

/// Generates a portable JAR entry and editable nogui setting without inspecting a script.
pub fn vanilla_server() -> Result<ConfigurationDraft> {
    vanilla_server_with_defaults(VANILLA_SERVER_JAR, true, &TemplateOptions::default())
}

/// Generates a vanilla launch draft using Host-configured entry JAR name, `nogui` default, and
/// template options.
pub fn vanilla_server_with_defaults(
    vanilla_jar: &str,
    nogui: bool,
    template_options: &TemplateOptions<'_>,
) -> Result<ConfigurationDraft> {
    let draft = ConfigurationDraft {
        launch: LaunchConfig {
            version: 1,
            platform: None,
            process: Process::default(),
            jvm: Arguments::default(),
            entry: JavaEntry::Jar {
                path: vanilla_jar.into(),
            },
            application: Arguments::default(),
        },
        imported: vec![ImportedSetting {
            field: "server.nogui".into(),
            value: ImportedValue::Boolean(nogui),
        }],
    };
    let conf = decode_conf(&draft.template_with_options(template_options)?)?;
    draft.launch.validate()?;
    validate_pair(&draft.launch, &conf)?;
    Ok(draft)
}
