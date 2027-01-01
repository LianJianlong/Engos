//! Shared opt-in local FreeCAD subprocess protocol for Engos kernel adapters.
//! No user/project macros, no shell, no remote service or automatic installation.
use std::{path::{Path,PathBuf},process::{Command,Stdio},sync::{Arc,atomic::{AtomicBool,Ordering}},thread,time::{Duration,Instant}};
use uuid::Uuid;
const MAX_RESULT:u64=16*1024*1024;
#[derive(Clone,Debug,PartialEq)]
pub(crate) struct Runtime{pub(crate) python:String,pub(crate) module_dir:String}
impl Runtime{pub(crate) fn default_local()->Self{
    let python=std::env::var("ENGOS_FREECAD_PYTHON").ok().unwrap_or_else(||if cfg!(target_os="linux"){"/usr/bin/python3".into()}else{String::new()});let module_dir=std::env::var("ENGOS_FREECAD_MODULE_DIR").ok().unwrap_or_else(||if cfg!(target_os="linux"){"/usr/lib/freecad-python3/lib".into()}else{String::new()});Self{python,module_dir}
}}
struct TempJob(PathBuf);impl Drop for TempJob{fn drop(&mut self){let _=std::fs::remove_dir_all(&self.0);}}
pub(crate) fn execute(runtime:Runtime,worker_source:&str,req:&serde_json::Value,cancel:Arc<AtomicBool>,operation:&str)->Result<Vec<u8>,String>{
    let python=Path::new(&runtime.python);let modules=Path::new(&runtime.module_dir);if !python.is_absolute()||!python.is_file()||!modules.is_absolute()||!modules.is_dir(){return Err(format!("{operation}需要可用本机FreeCAD Python及模块绝对路径；未生成替代图线"));}
    let tmp=TempJob(std::env::temp_dir().join(format!("engos-kernel-{}",Uuid::new_v4())));std::fs::create_dir(&tmp.0).map_err(|e|e.to_string())?;
    #[cfg(unix)]{use std::os::unix::fs::PermissionsExt;std::fs::set_permissions(&tmp.0,std::fs::Permissions::from_mode(0o700)).map_err(|e|e.to_string())?;}
    let worker=tmp.0.join("worker.py");let input=tmp.0.join("request.json");let output=tmp.0.join("result.json");let errfile=tmp.0.join("stderr.txt");let stdout=tmp.0.join("stdout.txt");let raw=serde_json::to_vec(&req).map_err(|e|e.to_string())?;if raw.len()>8*1024*1024{return Err(format!("{operation}输入超过8MiB"));}
    std::fs::write(&worker,worker_source).map_err(|e|e.to_string())?;std::fs::write(&input,raw).map_err(|e|e.to_string())?;
    let mut cmd=Command::new(python);cmd.arg("-I").arg(&worker).arg(&input).arg(&output).arg(modules).current_dir(&tmp.0).stdin(Stdio::null()).stdout(Stdio::from(std::fs::File::create(&stdout).map_err(|e|e.to_string())?)).stderr(Stdio::from(std::fs::File::create(&errfile).map_err(|e|e.to_string())?));
    if cfg!(target_os="linux"){cmd.env("QT_QPA_PLATFORM","offscreen");let mut paths=vec![modules.to_path_buf()];if let Some(value)=std::env::var_os("LD_LIBRARY_PATH"){paths.extend(std::env::split_paths(&value));}cmd.env("LD_LIBRARY_PATH",std::env::join_paths(paths).map_err(|e|e.to_string())?);}
    #[cfg(windows)]{use std::os::windows::process::CommandExt;cmd.creation_flags(0x08000000);}
    let mut child=cmd.spawn().map_err(|e|format!("{operation}本机进程不可用：{e}"))?;let start=Instant::now();let status=loop{
        let over=[&output,&errfile,&stdout].iter().any(|p|std::fs::metadata(p).is_ok_and(|m|m.len()>MAX_RESULT));if cancel.load(Ordering::Relaxed)||start.elapsed()>Duration::from_secs(30)||over{let _=child.kill();let _=child.wait();return Err(format!("{operation}已取消、超时或输出超过限制；原工作图不变"));}
        match child.try_wait(){Ok(Some(s))=>break s,Ok(None)=>thread::sleep(Duration::from_millis(30)),Err(e)=>{let _=child.kill();let _=child.wait();return Err(e.to_string());}}
    };
    if !status.success(){let errmsg=std::fs::read_to_string(&errfile).unwrap_or_default();let msg=errmsg.lines().last().unwrap_or("FreeCAD backend returned nonzero exit");return Err(format!("{operation}计算失败：{}",msg.chars().take(220).collect::<String>()));}
    if std::fs::metadata(&output).map_err(|_|format!("{operation}未生成实际结果"))?.len()>MAX_RESULT{return Err(format!("{operation}输出超过限制"));}
    std::fs::read(&output).map_err(|e|e.to_string())
}
/// Every operation uses the same identity envelope; operation-specific data is
/// validated by its adapter before any Engos write.
pub(crate) fn verify_envelope(req:&serde_json::Value,out:&serde_json::Value)->Result<(),String>{
    for key in ["schema","operation","units","request_id","source_uuid","source_sha256","source_revision"]{if req.get(key).is_none()||req[key]!=out[key]{return Err(format!("FreeCAD response envelope mismatch: {key}"));}}Ok(())
}
