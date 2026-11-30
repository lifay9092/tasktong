//! 服务端配置：命令行参数 + 环境变量。

use std::env;
use std::path::PathBuf;

pub struct Config {
    pub listen: String,
    pub db_path: PathBuf,
    pub token: String,
    pub tls_cert: Option<PathBuf>,
    pub tls_key: Option<PathBuf>,
    pub backup_dir: Option<PathBuf>,
    pub backup_retention_days: u64,
}

impl Config {
    pub fn from_args() -> Result<Self, String> {
        let args: Vec<String> = env::args().collect();
        let mut listen = env::var("SYNC_LISTEN").unwrap_or_else(|_| "0.0.0.0:8787".into());
        let mut db_path = PathBuf::from(
            env::var("SYNC_DB").unwrap_or_else(|_| "./sync-server.db".into()),
        );
        let mut token = env::var("SYNC_TOKEN").unwrap_or_default();
        let mut tls_cert = env::var("SYNC_TLS_CERT").ok().map(PathBuf::from);
        let mut tls_key = env::var("SYNC_TLS_KEY").ok().map(PathBuf::from);
        let mut backup_dir = env::var("SYNC_BACKUP_DIR").ok().map(PathBuf::from);
        let backup_retention_days = env::var("SYNC_BACKUP_RETENTION_DAYS")
            .ok()
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(30);

        let mut i = 1;
        while i < args.len() {
            match args[i].as_str() {
                "--listen" => { listen = next(&args, &mut i)?; }
                "--db" => { db_path = PathBuf::from(next(&args, &mut i)?); }
                "--token" => { token = next(&args, &mut i)?; }
                "--tls-cert" => { tls_cert = Some(PathBuf::from(next(&args, &mut i)?)); }
                "--tls-key" => { tls_key = Some(PathBuf::from(next(&args, &mut i)?)); }
                "--backup-dir" => { backup_dir = Some(PathBuf::from(next(&args, &mut i)?)); }
                "--help" => {
                    println!("任务通 Sync Server\n\
                        用法: sync-server [选项]\n\
                        --listen <addr>   监听地址 (默认 0.0.0.0:8787)\n\
                        --db <path>       数据库路径 (默认 ./sync-server.db)\n\
                        --token <token>   API Token（必填，或用 SYNC_TOKEN）\n\
                        --tls-cert <pem>  TLS 证书\n\
                        --tls-key <pem>   TLS 私钥\n\
                        --backup-dir <dir> 备份目录（默认 db 同目录下 backups/）\n\
                        环境变量: SYNC_LISTEN / SYNC_DB / SYNC_TOKEN / SYNC_TLS_CERT / SYNC_TLS_KEY\n\
                                  SYNC_BACKUP_DIR / SYNC_BACKUP_RETENTION_DAYS（默认 30 天）");
                    std::process::exit(0);
                }
                other => return Err(format!("未知参数: {other}（用 --help 查看用法）")),
            }
            i += 1;
        }

        if token.trim().is_empty() {
            return Err("必须提供 API Token：--token <token> 或 SYNC_TOKEN".into());
        }
        if tls_cert.is_some() != tls_key.is_some() {
            return Err("--tls-cert 与 --tls-key 必须同时提供".into());
        }
        Ok(Self { listen, db_path, token, tls_cert, tls_key, backup_dir, backup_retention_days })
    }
}

fn next(args: &[String], i: &mut usize) -> Result<String, String> {
    *i += 1;
    args.get(*i)
        .cloned()
        .ok_or_else(|| format!("参数 {} 缺少值", args[*i - 1]))
}
