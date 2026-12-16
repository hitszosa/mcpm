//! Minecraft `server.properties` facade: ISO-8859-1 Java Properties codec, RCON & port
//! semantics, lossless `config` CLI editing/redaction, and dynamic schema descriptor.

// Imports

use crate::local::managed::schema::ConfigSchema;

// Re-exported Modules

mod codec;
pub use codec::{Properties, parse_bytes, parse_ordered, remove_key, upsert_key};

mod edit;
pub use edit::{
    PropertiesMutation, bind_mutations, get_properties, mutate_properties, resolve_properties_path,
    resolve_properties_path_locked, show_properties, validate_properties,
    validate_properties_locked,
};

mod rcon;
pub use rcon::{
    DEFAULT_RCON_PORT, InitRconProbe, InteractiveRconEnabled, PortField, PreparedRconWrite,
    RCON_KEYS, REDACTED_PLACEHOLDER, RconConnectionProperties, RconEndpointConfig, RconProperties,
    apply_disable_rcon, apply_interactive_enable, apply_prepared_rcon, create_rcon,
    inspect_rcon_for_init, is_secret_key, parse_rcon_port, prepare_explicit_rcon,
    properties_path_from_launch, properties_path_from_working_dir,
    properties_path_in_working_directory, redact_raw_file, supports_rcon_properties,
};

/// Returns the non-strict dynamic schema descriptor for `server.properties`.
pub fn schema() -> ConfigSchema {
    ConfigSchema::dynamic()
}

#[cfg(test)]
mod tests;
