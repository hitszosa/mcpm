//! JVM structured-field mapping, validation, argument generation, and read-only override detection.

use super::*;
use crate::local::java::command;
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Origin of a JVM option when comparing effective command-line order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum JvmOptionSource {
    LaunchExtraArguments,
    ConfStructured { field: String },
    ConfExtraArguments,
}

/// Objective observation that an earlier JVM option and a later structured/raw option target
/// the same underlying JVM setting.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JvmOverrideWarning {
    pub earlier_flag: String,
    pub earlier_source: JvmOptionSource,
    pub later_flag: String,
    pub later_source: JvmOptionSource,
}

/// Detects potential JVM option overrides between active structured `conf.toml` fields and raw
/// `extraArguments` in `launch.toml` or `conf.toml`.
///
/// This check is purely read-only and infallible: unknown flags, non-standard syntax, or a
/// trailing multi-token option without an operand are safely skipped without blocking launch.
pub fn detect_jvm_overrides(launch: &LaunchConfig, conf: &ServerConfig) -> Vec<JvmOverrideWarning> {
    let active: HashMap<StructuredJvmField, String> =
        structured_flags(&conf.jvm).into_iter().collect();
    if active.is_empty() {
        return Vec::new();
    }
    let mut warnings = Vec::new();
    for raw in command::raw_jvm_options(&launch.jvm.extra_arguments) {
        if let Some(field) = StructuredJvmField::match_flag(raw)
            && let Some(generated) = active.get(&field)
        {
            warnings.push(JvmOverrideWarning {
                earlier_flag: raw.to_owned(),
                earlier_source: JvmOptionSource::LaunchExtraArguments,
                later_flag: generated.clone(),
                later_source: JvmOptionSource::ConfStructured {
                    field: field.field_name().to_owned(),
                },
            });
        }
    }
    for raw in command::raw_jvm_options(&conf.jvm.extra_arguments) {
        if let Some(field) = StructuredJvmField::match_flag(raw)
            && let Some(generated) = active.get(&field)
        {
            warnings.push(JvmOverrideWarning {
                earlier_flag: generated.clone(),
                earlier_source: JvmOptionSource::ConfStructured {
                    field: field.field_name().to_owned(),
                },
                later_flag: raw.to_owned(),
                later_source: JvmOptionSource::ConfExtraArguments,
            });
        }
    }
    warnings
}

/// Single-truth identity for structured `[jvm]` fields owned by `conf.toml`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum StructuredJvmField {
    HeapInitial,
    HeapMaximum,
    HeapYoung,
    HeapMaximumRam,
    HeapInitialPercentage,
    HeapMinimumPercentage,
    HeapMaximumPercentage,
    ThreadStack,
    MetaspaceInitial,
    MetaspaceMaximum,
    MetaspaceCompressedClassSpace,
    DirectMaximum,
    CodeCacheInitial,
    CodeCacheMaximum,
    GcCollector,
    GcMaxPauseMillis,
    GcParallelThreads,
    GcConcurrentThreads,
    GcDisableExplicit,
    GcExplicitConcurrent,
    GcStringDeduplication,
    GcG1RegionSize,
    GcG1ReservePercentage,
    GcG1InitiatingOccupancyPercentage,
    MemoryPreTouch,
    MemoryLargePages,
}

impl StructuredJvmField {
    /// Canonical dotted `conf.toml` field path for this structured setting.
    pub(crate) fn field_name(self) -> &'static str {
        match self {
            Self::HeapInitial => "jvm.heap.initial",
            Self::HeapMaximum => "jvm.heap.maximum",
            Self::HeapYoung => "jvm.heap.young",
            Self::HeapMaximumRam => "jvm.heap.maximumRAM",
            Self::HeapInitialPercentage => "jvm.heap.initialPercentage",
            Self::HeapMinimumPercentage => "jvm.heap.minimumPercentage",
            Self::HeapMaximumPercentage => "jvm.heap.maximumPercentage",
            Self::ThreadStack => "jvm.threadStack",
            Self::MetaspaceInitial => "jvm.metaspace.initial",
            Self::MetaspaceMaximum => "jvm.metaspace.maximum",
            Self::MetaspaceCompressedClassSpace => "jvm.metaspace.compressedClassSpace",
            Self::DirectMaximum => "jvm.direct.maximum",
            Self::CodeCacheInitial => "jvm.codeCache.initial",
            Self::CodeCacheMaximum => "jvm.codeCache.maximum",
            Self::GcCollector => "jvm.gc.collector",
            Self::GcMaxPauseMillis => "jvm.gc.maxPauseMillis",
            Self::GcParallelThreads => "jvm.gc.parallelThreads",
            Self::GcConcurrentThreads => "jvm.gc.concurrentThreads",
            Self::GcDisableExplicit => "jvm.gc.disableExplicit",
            Self::GcExplicitConcurrent => "jvm.gc.explicitConcurrent",
            Self::GcStringDeduplication => "jvm.gc.stringDeduplication",
            Self::GcG1RegionSize => "jvm.gc.g1.regionSize",
            Self::GcG1ReservePercentage => "jvm.gc.g1.reservePercentage",
            Self::GcG1InitiatingOccupancyPercentage => "jvm.gc.g1.initiatingOccupancyPercentage",
            Self::MemoryPreTouch => "jvm.memory.preTouch",
            Self::MemoryLargePages => "jvm.memory.largePages",
        }
    }

    /// Maps a raw JVM option token to the structured `conf.toml` field it targets, if any.
    pub(crate) fn match_flag(argument: &str) -> Option<Self> {
        for spec in SIZE_FLAGS {
            if let SizeFlagSyntax::ShortX { prefix, .. } = spec.syntax
                && argument.starts_with(prefix)
            {
                return Some(spec.field);
            }
        }
        let flag = argument.strip_prefix("-XX:")?;
        if let Some(name) = flag.strip_prefix(['+', '-']) {
            if Collector::from_flag(name).is_some() || EXTRA_COLLECTOR_FLAGS.contains(&name) {
                return Some(Self::GcCollector);
            }
            return BOOL_FLAGS
                .iter()
                .find(|(_, flag_name, _)| *flag_name == name)
                .map(|(field, _, _)| *field);
        }
        let (name, _) = flag.split_once('=')?;
        if let Some(spec) = SIZE_FLAGS.iter().find(|spec| {
            matches!(spec.syntax, SizeFlagSyntax::XxName(flag_name) if flag_name == name)
        }) {
            return Some(spec.field);
        }
        if let Some(&(_, field, _)) = XX_SIZE_ALIASES
            .iter()
            .find(|(alias, _, _)| *alias == name)
        {
            return Some(field);
        }
        if let Some(&(field, _, _)) = PERCENTAGE_FLAGS
            .iter()
            .find(|(_, flag_name, _)| *flag_name == name)
        {
            return Some(field);
        }
        U32_FLAGS
            .iter()
            .find(|(_, flag_name, _)| *flag_name == name)
            .map(|(field, _, _)| *field)
    }

    /// Extracts a lossless structured import value from a raw JVM flag.
    ///
    /// When `standard_x_only` is true (an order-sensitive `-XX:` switch is present), only
    /// `-Xms`, `-Xmx`, and `-Xss` are extracted so `-XX:` flags remain in their exact order.
    pub(crate) fn extract_import_value(
        argument: &str,
        standard_x_only: bool,
    ) -> Option<(Self, ImportedValue)> {
        for spec in SIZE_FLAGS {
            if let SizeFlagSyntax::ShortX { prefix, standard_x } = spec.syntax
                && let Some(value) = argument.strip_prefix(prefix)
            {
                return (!standard_x_only || standard_x)
                    .then(|| (spec.field, ImportedValue::String(value.into())));
            }
        }
        if standard_x_only {
            return None;
        }
        let flag = argument.strip_prefix("-XX:")?;
        if let Some((enabled, name)) = flag
            .strip_prefix('+')
            .map(|name| (true, name))
            .or_else(|| flag.strip_prefix('-').map(|name| (false, name)))
        {
            if enabled && let Some(collector) = Collector::from_flag(name) {
                return Some((
                    Self::GcCollector,
                    ImportedValue::String(collector.as_str().into()),
                ));
            }
            return BOOL_FLAGS
                .iter()
                .find(|(_, flag_name, _)| *flag_name == name)
                .map(|(field, _, _)| (*field, ImportedValue::Boolean(enabled)));
        }
        let (name, value) = flag.split_once('=')?;
        if let Some(spec) = SIZE_FLAGS.iter().find(|spec| {
            matches!(spec.syntax, SizeFlagSyntax::XxName(flag_name) if flag_name == name)
        }) {
            return Some((spec.field, ImportedValue::String(value.into())));
        }
        if let Some(&(_, field, true)) = XX_SIZE_ALIASES
            .iter()
            .find(|(alias, _, _)| *alias == name)
        {
            return Some((field, ImportedValue::String(value.into())));
        }
        U32_FLAGS
            .iter()
            .find(|(_, flag_name, _)| *flag_name == name)
            .and_then(|(field, _, _)| {
                parse_canonical_u32(value).map(|n| (*field, ImportedValue::Integer(n.into())))
            })
    }
}

/// Identifies JVM tuning options that belong in `conf.toml` rather than fixed `launch.toml`.
pub(crate) fn is_tuning_flag(argument: &str) -> bool {
    argument.starts_with("-XX:")
        || SIZE_FLAGS.iter().any(|spec| match spec.syntax {
            SizeFlagSyntax::ShortX { prefix, .. } => argument.starts_with(prefix),
            SizeFlagSyntax::XxName(_) => false,
        })
        || matches!(argument, "-Xincgc" | "-Xnoclassgc")
}

/// Identifies HotSpot VM option switches whose position affects how later `-XX:` flags are parsed.
pub(crate) fn is_order_sensitive_switch(argument: &str) -> bool {
    let Some(flag) = argument.strip_prefix("-XX:") else {
        return false;
    };
    let name = flag.trim_start_matches(['+', '-']).split('=').next();
    matches!(
        name,
        Some(
            "UnlockExperimentalVMOptions"
                | "UnlockDiagnosticVMOptions"
                | "IgnoreUnrecognizedVMOptions"
        )
    )
}

pub(crate) fn validate(conf: &ServerConfig) -> Result<()> {
    ensure!(
        conf.version == 1,
        "unsupported conf.toml version {}",
        conf.version
    );
    if let Some(executable) = &conf.java.executable {
        nonempty(executable, "java.executable")?;
    }
    for spec in SIZE_FLAGS {
        if let Some(value) = (spec.get)(&conf.jvm) {
            ensure!(
                !value.contains('\0'),
                "NUL in JVM setting {}",
                spec.format_flag("")
            );
        }
    }
    validate_arguments(&conf.application.extra_arguments)?;
    command::validate_jvm(&conf.jvm.extra_arguments)?;
    Ok(())
}

pub(crate) fn generate(conf: &ServerConfig) -> Result<Vec<String>> {
    let mut result: Vec<String> = structured_flags(&conf.jvm)
        .into_iter()
        .map(|(_, flag)| flag)
        .collect();
    result.extend(conf.jvm.extra_arguments.iter().cloned());
    Ok(result)
}

pub(crate) fn validate_arguments(arguments: &[String]) -> Result<()> {
    ensure!(
        arguments.iter().all(|value| !value.contains('\0')),
        "NUL in application argument"
    );
    Ok(())
}

impl Collector {
    const ALL: &[Self] = &[
        Self::Serial,
        Self::Parallel,
        Self::G1,
        Self::Zgc,
        Self::Shenandoah,
        Self::Epsilon,
    ];

    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Serial => "serial",
            Self::Parallel => "parallel",
            Self::G1 => "g1",
            Self::Zgc => "zgc",
            Self::Shenandoah => "shenandoah",
            Self::Epsilon => "epsilon",
        }
    }

    pub(crate) fn flag(self) -> &'static str {
        match self {
            Self::Serial => "UseSerialGC",
            Self::Parallel => "UseParallelGC",
            Self::G1 => "UseG1GC",
            Self::Zgc => "UseZGC",
            Self::Shenandoah => "UseShenandoahGC",
            Self::Epsilon => "UseEpsilonGC",
        }
    }

    fn from_flag(flag: &str) -> Option<Self> {
        Self::ALL
            .iter()
            .copied()
            .find(|collector| collector.flag() == flag)
    }
}

fn structured_flags(jvm: &Jvm) -> Vec<(StructuredJvmField, String)> {
    let mut result = Vec::new();
    for spec in SIZE_FLAGS {
        if let Some(value) = (spec.get)(jvm) {
            result.push((spec.field, spec.format_flag(value)));
        }
    }
    for &(field, name, get) in PERCENTAGE_FLAGS {
        if let Some(value) = get(jvm) {
            result.push((field, format!("-XX:{name}={value}")));
        }
    }
    if let Some(collector) = jvm.gc.collector {
        result.push((
            StructuredJvmField::GcCollector,
            format!("-XX:+{}", collector.flag()),
        ));
    }
    for &(field, name, get) in U32_FLAGS {
        if let Some(value) = get(jvm) {
            result.push((field, format!("-XX:{name}={value}")));
        }
    }
    for &(field, name, get) in BOOL_FLAGS {
        if let Some(value) = get(jvm) {
            result.push((
                field,
                format!("-XX:{}{name}", if value { '+' } else { '-' }),
            ));
        }
    }
    result
}

enum SizeFlagSyntax {
    ShortX {
        prefix: &'static str,
        standard_x: bool,
    },
    XxName(&'static str),
}

struct SizeFlagSpec {
    field: StructuredJvmField,
    syntax: SizeFlagSyntax,
    get: fn(&Jvm) -> Option<&str>,
}

impl SizeFlagSpec {
    fn format_flag(&self, value: &str) -> String {
        match self.syntax {
            SizeFlagSyntax::ShortX { prefix, .. } => format!("{prefix}{value}"),
            SizeFlagSyntax::XxName(name) => format!("-XX:{name}={value}"),
        }
    }
}

const SIZE_FLAGS: &[SizeFlagSpec] = &[
    SizeFlagSpec {
        field: StructuredJvmField::HeapInitial,
        syntax: SizeFlagSyntax::ShortX {
            prefix: "-Xms",
            standard_x: true,
        },
        get: |jvm| jvm.heap.initial.as_deref(),
    },
    SizeFlagSpec {
        field: StructuredJvmField::HeapMaximum,
        syntax: SizeFlagSyntax::ShortX {
            prefix: "-Xmx",
            standard_x: true,
        },
        get: |jvm| jvm.heap.maximum.as_deref(),
    },
    SizeFlagSpec {
        field: StructuredJvmField::HeapYoung,
        syntax: SizeFlagSyntax::ShortX {
            prefix: "-Xmn",
            standard_x: false,
        },
        get: |jvm| jvm.heap.young.as_deref(),
    },
    SizeFlagSpec {
        field: StructuredJvmField::HeapMaximumRam,
        syntax: SizeFlagSyntax::XxName("MaxRAM"),
        get: |jvm| jvm.heap.maximum_ram.as_deref(),
    },
    SizeFlagSpec {
        field: StructuredJvmField::ThreadStack,
        syntax: SizeFlagSyntax::ShortX {
            prefix: "-Xss",
            standard_x: true,
        },
        get: |jvm| jvm.thread_stack.as_deref(),
    },
    SizeFlagSpec {
        field: StructuredJvmField::MetaspaceInitial,
        syntax: SizeFlagSyntax::XxName("MetaspaceSize"),
        get: |jvm| jvm.metaspace.initial.as_deref(),
    },
    SizeFlagSpec {
        field: StructuredJvmField::MetaspaceMaximum,
        syntax: SizeFlagSyntax::XxName("MaxMetaspaceSize"),
        get: |jvm| jvm.metaspace.maximum.as_deref(),
    },
    SizeFlagSpec {
        field: StructuredJvmField::MetaspaceCompressedClassSpace,
        syntax: SizeFlagSyntax::XxName("CompressedClassSpaceSize"),
        get: |jvm| jvm.metaspace.compressed_class_space.as_deref(),
    },
    SizeFlagSpec {
        field: StructuredJvmField::DirectMaximum,
        syntax: SizeFlagSyntax::XxName("MaxDirectMemorySize"),
        get: |jvm| jvm.direct.maximum.as_deref(),
    },
    SizeFlagSpec {
        field: StructuredJvmField::CodeCacheInitial,
        syntax: SizeFlagSyntax::XxName("InitialCodeCacheSize"),
        get: |jvm| jvm.code_cache.initial.as_deref(),
    },
    SizeFlagSpec {
        field: StructuredJvmField::CodeCacheMaximum,
        syntax: SizeFlagSyntax::XxName("ReservedCodeCacheSize"),
        get: |jvm| jvm.code_cache.maximum.as_deref(),
    },
    SizeFlagSpec {
        field: StructuredJvmField::GcG1RegionSize,
        syntax: SizeFlagSyntax::XxName("G1HeapRegionSize"),
        get: |jvm| jvm.gc.g1.region_size.as_deref(),
    },
];

/// `-XX:<name>=<value>` aliases for `-X*` structured size fields, with whether lossless import is supported.
const XX_SIZE_ALIASES: &[(&str, StructuredJvmField, bool)] = &[
    ("InitialHeapSize", StructuredJvmField::HeapInitial, true),
    ("MaxHeapSize", StructuredJvmField::HeapMaximum, true),
    ("NewSize", StructuredJvmField::HeapYoung, false),
    ("MaxNewSize", StructuredJvmField::HeapYoung, false),
    ("ThreadStackSize", StructuredJvmField::ThreadStack, false),
];

/// Additional HotSpot collector selection flags that target `jvm.gc.collector`
/// without mapping to a structured `Collector` variant.
const EXTRA_COLLECTOR_FLAGS: &[&str] = &["UseParallelOldGC", "UseConcMarkSweepGC"];

type ValueFlagSpec<T> = (StructuredJvmField, &'static str, fn(&Jvm) -> Option<T>);

const PERCENTAGE_FLAGS: &[ValueFlagSpec<f64>] = &[
    (
        StructuredJvmField::HeapInitialPercentage,
        "InitialRAMPercentage",
        |jvm| jvm.heap.initial_percentage,
    ),
    (
        StructuredJvmField::HeapMinimumPercentage,
        "MinRAMPercentage",
        |jvm| jvm.heap.minimum_percentage,
    ),
    (
        StructuredJvmField::HeapMaximumPercentage,
        "MaxRAMPercentage",
        |jvm| jvm.heap.maximum_percentage,
    ),
];

const U32_FLAGS: &[ValueFlagSpec<u32>] = &[
    (
        StructuredJvmField::GcMaxPauseMillis,
        "MaxGCPauseMillis",
        |jvm| jvm.gc.max_pause_millis,
    ),
    (
        StructuredJvmField::GcParallelThreads,
        "ParallelGCThreads",
        |jvm| jvm.gc.parallel_threads,
    ),
    (
        StructuredJvmField::GcConcurrentThreads,
        "ConcGCThreads",
        |jvm| jvm.gc.concurrent_threads,
    ),
    (
        StructuredJvmField::GcG1ReservePercentage,
        "G1ReservePercent",
        |jvm| jvm.gc.g1.reserve_percentage,
    ),
    (
        StructuredJvmField::GcG1InitiatingOccupancyPercentage,
        "InitiatingHeapOccupancyPercent",
        |jvm| jvm.gc.g1.initiating_occupancy_percentage,
    ),
];

const BOOL_FLAGS: &[ValueFlagSpec<bool>] = &[
    (
        StructuredJvmField::GcDisableExplicit,
        "DisableExplicitGC",
        |jvm| jvm.gc.disable_explicit,
    ),
    (
        StructuredJvmField::GcExplicitConcurrent,
        "ExplicitGCInvokesConcurrent",
        |jvm| jvm.gc.explicit_concurrent,
    ),
    (
        StructuredJvmField::GcStringDeduplication,
        "UseStringDeduplication",
        |jvm| jvm.gc.string_deduplication,
    ),
    (
        StructuredJvmField::MemoryPreTouch,
        "AlwaysPreTouch",
        |jvm| jvm.memory.pre_touch,
    ),
    (
        StructuredJvmField::MemoryLargePages,
        "UseLargePages",
        |jvm| jvm.memory.large_pages,
    ),
];

fn parse_canonical_u32(value: &str) -> Option<u32> {
    let parsed = value.parse::<u32>().ok()?;
    (parsed.to_string() == value).then_some(parsed)
}
