use nix::unistd::{fork, ForkResult, execvp, pipe, dup2, close, Pid};
use nix::sys::wait::waitpid;
use std::ffi::CString;
use std::io::{self, Write};
use std::env;
use std::path::Path;
use std::fs::File;
use std::os::unix::io::{AsRawFd, IntoRawFd, RawFd};
use std::process::exit;
use anyhow::Result;

fn main() {
    loop {
        let cwd = env::current_dir().unwrap();
        print!("{}$ ", cwd.display());
        io::stdout().flush().unwrap();

        let mut input = String::new();
        match io::stdin().read_line(&mut input) {
            Ok(0) => break,
            Ok(_) => {}
            Err(_) => {
                eprintln!("Failed to read line.");
                continue;
            }
        }

        let input = input.trim();
        if input.is_empty() {
            continue;
        }

        if input == "exit" {
            exit(0);
        }

        if input.starts_with("cd ") {
            let target_dir = input.strip_prefix("cd ").unwrap();
            let path = Path::new(target_dir);
            if let Err(e) = env::set_current_dir(path) {
                eprintln!("cd error: {}", e);
            }
            continue;
        }

        if let Err(e) = run_pipeline(input) {
            eprintln!("Error: {}", e);
        }
    }
}

fn run_pipeline(command_line: &str) -> Result<()> {
    let mut input_file = None;
    let mut output_file = None;
    let mut command_line = command_line.to_string();

    if let Some((cmd, out)) = command_line.rsplit_once(" > ").map(|(c, o)| (c.to_string(), o.to_string())){
        command_line = cmd.to_string();
        output_file = Some(out.trim().to_string());
    }

    if let Some((inp, cmd)) = command_line.split_once(" < ").map(|(i, c)| (i.to_string(), c.to_string())) {
        command_line = inp.trim().to_string();
        input_file = Some(cmd.trim().to_string());
    }

    let commands: Vec<&str> = command_line.split('|').map(str::trim).collect();
    let mut fds: Vec<(RawFd, RawFd)> = vec![];

    for _ in 0..commands.len() - 1 {
        let (read_fd, write_fd) = pipe()?;
        fds.push((read_fd.into_raw_fd(), write_fd.into_raw_fd()));
    }

    for (i, cmd) in commands.iter().enumerate() {
        match unsafe { fork()? } {
            ForkResult::Child => {
                if i == 0 {
                    if let Some(ref file) = input_file {
                        let file = File::open(file)?;
                        dup2(file.as_raw_fd(), 0)?;
                    }
                }

                if i == commands.len() - 1 {
                    if let Some(ref file) = output_file {
                        let file = File::create(file)?;
                        dup2(file.as_raw_fd(), 1)?;
                    }
                }

                if i > 0 {
                    dup2(fds[i - 1].0, 0)?;
                }

                if i < fds.len() {
                    dup2(fds[i].1, 1)?;
                }

                for &(read_fd, write_fd) in &fds {
                    let _ = close(read_fd);
                    let _ = close(write_fd);
                }

                let args: Vec<CString> = cmd
                    .split_whitespace()
                    .map(|s| CString::new(s).unwrap())
                    .collect();

                if args.is_empty() {
                    std::process::exit(1);
                }

                execvp(&args[0], &args)?;
                std::process::exit(1);
            }
            ForkResult::Parent { .. } => {}
        }
    }

    for &(read_fd, write_fd) in &fds {
        let _ = close(read_fd);
        let _ = close(write_fd);
    }

    for _ in 0..commands.len() {
        let _ = waitpid(Pid::from_raw(-1), None);
    }

    Ok(())
}
