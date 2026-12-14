//! Output contract mirror for `mcpm node config` (`Console`, `TSV` for `show`, and `JSON`).

#[allow(unused_imports)] // Mirror re-exports for 1:1 command contract discoverability
pub(crate) use crate::output::shared::config::{
    CONSOLE_JSON_MODE, Get as GetOutput, Mutate as PatchOutput, Mutate as SetOutput,
    Mutate as UnsetOutput, Path as PathOutput, SHOW_MODE, Schema as SchemaOutput,
    Show as ShowOutput, ShowColumn, Validate as ValidateOutput,
    json::{
        Get as GetJson, Mutate as PatchJson, Mutate as SetJson, Mutate as UnsetJson,
        Path as PathJson, Schema as SchemaJson, Show as ShowJson, Validate as ValidateJson,
    },
};
