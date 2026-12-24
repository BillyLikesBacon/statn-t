use env_logger::Env;

pub fn init_logging(verbose: bool) {
    let level = if verbose { "debug" } else { "info" };
    let env = Env::default().default_filter_or(level);
    let _ = env_logger::Builder::from_env(env)
        .format_timestamp_secs()
        .try_init();
}
