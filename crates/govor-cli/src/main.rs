use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};
use govor_asr::ModelManager;
use govor_core::APP_NAME;
use govor_core::ipc::{IpcCommand, IpcResponse, ipc_socket_name};
use govor_core::pipeline::run_basic_pipeline;
#[cfg(not(windows))]
use interprocess::local_socket::{GenericFilePath, ToFsName};
use interprocess::local_socket::{Stream, traits::Stream as _};

#[derive(Parser)]
#[command(
    name = "govor-cli",
    about = "Headless CLI and remote control for Govor"
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Print OS, desktop, portals, microphones, models, and active backends.
    Doctor,
    /// Transcribe a WAV file offline using TinyASR.
    Transcribe {
        file: PathBuf,
        #[arg(long, default_value = "hr")]
        lang: String,
    },
    /// Toggle hands-free dictation in the running app.
    Toggle,
    /// Start dictation in the running app.
    Start,
    /// Stop dictation in the running app.
    Stop,
    /// Cancel active dictation in the running app.
    Cancel,
    /// Query status of the running app.
    Status,
    /// Compare local Ollama models on 20 Croatian + 20 English dictation cleanup samples.
    BenchAi {
        #[arg(long, default_value = "http://127.0.0.1:11434/v1")]
        endpoint: String,
        #[arg(long, default_value = "gemma4:e2b,gemma4:e4b,qwen3.5:4b")]
        models: String,
        #[arg(long, default_value_t = false)]
        allow_remote: bool,
    },
}

fn send_ipc(cmd: IpcCommand) -> Result<()> {
    let sock_name = ipc_socket_name();
    #[cfg(not(windows))]
    let name = sock_name
        .clone()
        .to_fs_name::<GenericFilePath>()
        .context("invalid IPC socket path")?;
    #[cfg(windows)]
    let name = {
        use interprocess::local_socket::{GenericNamespaced, ToNsName};
        sock_name
            .clone()
            .to_ns_name::<GenericNamespaced>()
            .context("invalid IPC pipe name")?
    };
    let mut stream = Stream::connect(name).with_context(|| {
        format!("could not connect to running {APP_NAME} instance at {sock_name}")
    })?;
    let payload = format!("{}\n", serde_json::to_string(&cmd)?);
    stream.write_all(payload.as_bytes())?;
    stream.flush()?;

    let mut line = String::new();
    let mut reader = BufReader::new(stream);
    reader.read_line(&mut line)?;
    if line.trim().is_empty() {
        bail!("empty response from {APP_NAME}");
    }
    let resp: IpcResponse = serde_json::from_str(line.trim())?;
    println!("[{}] {}", resp.state, resp.message);
    if !resp.ok {
        std::process::exit(1);
    }
    Ok(())
}

fn run_doctor() -> Result<()> {
    let diag = govor_platform::detect_diagnostics();
    println!("{APP_NAME} Diagnostics");
    println!(
        "  TinyASR version:  {} (vendored Apache-2.0)",
        govor_asr::lib_version()
    );
    println!("  OS / Arch:        {} ({})", diag.os, diag.arch);
    println!("  Desktop:          {}", diag.desktop);
    println!("  Display server:   {}", diag.display_server);
    println!(
        "  Portals found:    {}",
        if diag.portals.is_empty() {
            "none".to_string()
        } else {
            diag.portals.join(", ")
        }
    );
    println!("  Hotkey method:    {}", diag.hotkey_method);
    println!("  Paste method:     {}", diag.paste_method);
    println!("  Clipboard method: {}", diag.clipboard_method);
    println!("  Overlay method:   {}", diag.overlay_method);
    println!(
        "  Active app query: {}",
        if diag.active_app_supported {
            "supported"
        } else {
            "unavailable on this compositor"
        }
    );

    println!("  Microphones:");
    match govor_audio::list_input_devices() {
        Ok(devs) if !devs.is_empty() => {
            for d in devs {
                let mark = if d.is_default { " (default)" } else { "" };
                println!("    - {}{mark} [{}]", d.name, d.id);
            }
        }
        Ok(_) => println!("    - none detected"),
        Err(e) => println!("    - error: {e}"),
    }

    println!("  Installed models:");
    match ModelManager::default_location() {
        Ok(mgr) => {
            println!("    dir: {}", mgr.models_dir().display());
            let files = mgr.local_files_summary();
            if files.is_empty() {
                println!("    - none downloaded yet");
            } else {
                for (name, bytes, ver) in files {
                    let v = ver.map_or("?".to_string(), |v| format!("v{v}"));
                    println!("    - {name} ({:.2} MiB, {v})", bytes as f64 / 1_048_576.0);
                }
            }
        }
        Err(e) => println!("    - error: {e}"),
    }

    for note in diag.notes {
        println!("  Note: {note}");
    }
    Ok(())
}

async fn run_transcribe(file: PathBuf, lang: String) -> Result<()> {
    let samples = govor_audio::read_wav_16k_mono(&file)
        .with_context(|| format!("failed to read WAV {}", file.display()))?;
    let mgr = ModelManager::default_location()?;
    let entries = mgr.fetch_manifest(false).await?;
    let (asr_path, vad_path, par_path) = mgr
        .ensure_language_ready(&entries, &lang, &|p| {
            if p.phase == "unpacking" {
                eprintln!("unpacking {} ...", p.filename);
            }
        })
        .await?;

    let (words, load_ms, asr_ms) = govor_asr::transcribe_offline_sync(
        &asr_path,
        &vad_path,
        par_path.as_deref(),
        &lang,
        &samples,
        &[],
    )
    .map_err(|e| anyhow::anyhow!("{e}"))?;
    let out = run_basic_pipeline(&words);
    eprintln!(
        "audio={:.2}s load={load_ms}ms transcribe={asr_ms}ms words={}",
        samples.len() as f64 / 16_000.0,
        words.len()
    );
    println!("{}", out.final_text);
    Ok(())
}

fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .without_time()
        .init();

    let cli = Cli::parse();
    match cli.command {
        Commands::Doctor => run_doctor(),
        Commands::Transcribe { file, lang } => {
            let rt = tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()?;
            rt.block_on(run_transcribe(file, lang))
        }
        Commands::Toggle => send_ipc(IpcCommand::Toggle),
        Commands::Start => send_ipc(IpcCommand::Start),
        Commands::Stop => send_ipc(IpcCommand::Stop),
        Commands::Cancel => send_ipc(IpcCommand::Cancel),
        Commands::Status => send_ipc(IpcCommand::Status),
        Commands::BenchAi {
            endpoint,
            models,
            allow_remote,
        } => {
            let rt = tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()?;
            rt.block_on(async {
                for m in models.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                    println!("Benchmarking {m} against {endpoint} (40 samples: 20 HR + 20 EN)...");
                    match govor_ai::benchmark::run_benchmark_for_model(&endpoint, m, allow_remote)
                        .await
                    {
                        Ok(r) => println!(
                            "  {}: passed={}/{} failed={} avg={:.0}ms p95={}ms",
                            r.model,
                            r.passed_validation,
                            r.total,
                            r.failed_validation,
                            r.avg_latency_ms,
                            r.p95_latency_ms
                        ),
                        Err(e) => println!("  {m}: ERROR ({e})"),
                    }
                }
                Ok(())
            })
        }
    }
}
