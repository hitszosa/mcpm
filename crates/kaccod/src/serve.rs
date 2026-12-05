//! Remote operation registry on stdin/stdout; all diagnostics use stderr or log streams.

use anyhow::Result;
use kacco_exec::{
    messaging::Session,
    operation::{self, Operation},
    service::control::HelloInfo,
};
use std::sync::{Arc, OnceLock};

use crate::ServeArgs;

static IDS: OnceLock<Vec<String>> = OnceLock::new();

pub async fn run(args: ServeArgs) -> Result<()> {
    if let Some(app_name) = &args.app_name {
        let layout = kacco::config::AppLayout::from_app_name(app_name)?;
        kacco::config::layout::init(layout)?;
    }
    let mut backend_config = crate::config::load_backend_config(args.app_name.as_deref())?
        .with_daemon_executable(std::env::current_exe()?);
    if let Some(user_agent) = args.user_agent {
        backend_config = backend_config.with_default_user_agent(user_agent);
    }
    crate::logs::init(
        &backend_config.runtime.logging.serve_level,
        backend_config.runtime.logging.ansi,
    )?;
    kacco::config::init(backend_config)?;
    let mut registry = kacco::operations::registry()?;
    registry.register::<Hello>()?;
    registry.register::<crate::logs::Logs>()?;
    let _ = IDS.set(registry.ids().into_iter().map(str::to_owned).collect());
    let mut session = Session::new((tokio::io::stdin(), tokio::io::stdout()));
    operation::serve(&mut session, Arc::new(registry)).await?;
    Ok(())
}

struct Hello;
impl Operation for Hello {
    const ID: &'static str = "daemon.hello";
    type Input = ();
    type Output = HelloInfo;
    async fn run(_: ()) -> Result<HelloInfo> {
        Ok(HelloInfo {
            version: crate::BUILD_VERSION.into(),
            operations: IDS.get().cloned().unwrap_or_default(),
        })
    }
}
