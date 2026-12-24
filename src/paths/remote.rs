/// Programs that wrap another command: the program after them is the one
/// that runs, and how many arguments of their own each takes a value.
fn wrapped(args: &[String]) -> &[String] {
    let name = |a: &String| a.rsplit('/').next().unwrap_or(a).to_string();
    let Some(first) = args.first() else {
        return args;
    };
    let with_value: &[&str] = match name(first).as_str() {
        "sudo" | "doas" => &["-u", "-g", "-C", "-D", "-h", "-p", "-r", "-t", "-U"],
        "env" => &["-u", "-C", "-S", "-P"],
        "nice" => &["-n"],
        "nohup" | "time" | "caffeinate" => &["-w", "-t"],
        _ => return args,
    };
    let mut i = 1;
    while i < args.len() {
        let a = &args[i];
        if with_value.contains(&a.as_str()) {
            i += 2;
        } else if a.starts_with('-') || (name(first) == "env" && a.contains('=')) {
            i += 1;
        } else {
            return wrapped(&args[i..]);
        }
    }
    &args[args.len()..]
}

/// The subcommand of `args` (a program and its arguments): the first that
/// is no option nor the value of one of `with_value`, and what follows it.
fn subcommand<'a>(args: &'a [String], with_value: &[&str]) -> Option<(&'a str, &'a [String])> {
    let mut i = 1;
    while i < args.len() {
        let a = args[i].as_str();
        if a == "--" {
            return None;
        }
        if !a.starts_with('-') {
            return Some((a, &args[i + 1..]));
        }
        i += if with_value.contains(&a) { 2 } else { 1 };
    }
    None
}

/// Options of `run` that take a value (docker, podman, kubectl).
const RUN_OPTIONS: &[&str] = &[
    "-e", "--env", "-v", "--volume", "-p", "--publish", "--port", "--name", "-w", "--workdir", "-u", "--user", "--network",
    "--net", "--entrypoint", "-l", "--label", "--labels", "--mount", "--platform", "--env-file", "-h", "--hostname",
    "--add-host", "--cpus", "-m", "--memory", "--restart", "--pull", "--device", "--cap-add", "--cap-drop",
    "--security-opt", "--log-driver", "--log-opt", "--ulimit", "--tmpfs", "--dns", "--gpus", "--ipc", "--pid",
    "--shm-size", "--expose", "--link", "--volumes-from", "--stop-signal", "--runtime", "--cidfile", "--group-add",
    "-a", "--attach", "--image", "--overrides", "-n", "--namespace", "-c", "--container", "--context", "--kubeconfig",
];

/// Whether the options of `run` (up to the image) ask for a terminal
/// (`-i`, `-t`, `-it`, `--interactive`, `--tty`, `--stdin`), and not to
/// detach.
fn interactive(args: &[String]) -> bool {
    let mut asks = false;
    let mut i = 0;
    while let Some(a) = args.get(i) {
        let a = a.as_str();
        if a == "--" || !a.starts_with('-') {
            break;
        }
        i += if RUN_OPTIONS.contains(&a) { 2 } else { 1 };
        match a {
            "--interactive" | "--tty" | "--stdin" | "--interactive=true" | "--tty=true" | "--stdin=true" => asks = true,
            "-d" | "--detach" | "--detach=true" => return false,
            a if !a.starts_with("--") && !a.contains('=') && a.len() <= 4 => {
                let flags = &a[1..];
                if flags.contains('d') {
                    return false;
                }
                asks |= flags.contains('i') || flags.contains('t');
            }
            _ => {}
        }
    }
    asks
}

const CONTAINER_OPTIONS: &[&str] = &[
    "-c", "--context", "--config", "-H", "--host", "-l", "--log-level", "--connection", "--url", "--identity", "--root",
    "--runroot", "-n", "--namespace", "--address", "-a", "-f", "--file", "-p", "--project-name", "--project-directory",
    "--profile", "--env-file",
];

const KUBE_OPTIONS: &[&str] = &[
    "-n", "--namespace", "--context", "--cluster", "--kubeconfig", "--user", "-s", "--server", "--token", "--as",
    "--as-group", "--request-timeout", "--cache-dir", "--certificate-authority", "--client-certificate", "--client-key",
    "--tls-server-name", "-v", "--v", "--log-file", "--profile", "--profile-output", "--config",
];

/// docker, podman and the like: `exec`, `attach`, `logs`, an interactive
/// `run`, and the same under `compose` and `container`.
fn container_remote(args: &[String]) -> bool {
    let under = |rest: &[String], f: fn(&[String]) -> bool| {
        let mut sub = vec![String::new()];
        sub.extend_from_slice(rest);
        f(&sub)
    };
    match subcommand(args, CONTAINER_OPTIONS) {
        Some(("exec" | "attach" | "logs", _)) => true,
        Some(("run", rest)) => interactive(rest),
        Some(("start", rest)) => rest.iter().any(|a| matches!(a.as_str(), "-a" | "-i" | "-ai" | "-ia" | "--attach" | "--interactive")),
        Some(("container", rest)) => under(rest, container_remote),
        Some(("compose", rest)) => under(rest, compose_remote),
        Some(("machine", rest)) => rest.first().is_some_and(|a| a == "ssh"),
        _ => false,
    }
}

/// `docker compose`: `exec`, `attach`, `logs`, and `run` unless detached.
fn compose_remote(args: &[String]) -> bool {
    match subcommand(args, CONTAINER_OPTIONS) {
        Some(("exec" | "attach" | "logs", _)) => true,
        Some(("run", rest)) => !rest.iter().take_while(|a| a.starts_with('-')).any(|a| a == "-d" || a == "--detach"),
        _ => false,
    }
}

/// Whether a program run with `args` (its name first, as `ps` shows it)
/// prints what another machine (or a container) prints: the paths in its
/// output are not on this disk. `ssh` and the like always; docker,
/// kubectl and the like only to run something inside (`exec`, `logs`, an
/// interactive `run`), not to build or apply local files.
pub fn is_remote(args: &[String]) -> bool {
    let args = wrapped(args);
    let Some(first) = args.first() else {
        return false;
    };
    let name = first.rsplit('/').next().unwrap_or(first);
    let name = name.strip_prefix('-').unwrap_or(name);
    let has = |word: &str| args[1..].iter().any(|a| a == word);
    let sub = || subcommand(args, &[]).map(|(s, _)| s);
    match name {
        "ssh" | "autossh" | "sshpass" | "mosh" | "mosh-client" | "et" | "telnet" | "nsenter" | "lima" => true,
        "docker" | "podman" | "nerdctl" | "finch" => container_remote(args),
        "docker-compose" | "podman-compose" => compose_remote(args),
        "kubectl" | "oc" => match subcommand(args, KUBE_OPTIONS) {
            Some(("exec" | "attach" | "logs" | "debug" | "rsh", _)) => true,
            // `kubectl run NAME --image=x -it`: options after the name too.
            Some(("run", rest)) => rest
                .iter()
                .take_while(|a| *a != "--")
                .any(|a| matches!(a.as_str(), "-i" | "-t" | "-it" | "-ti" | "--stdin" | "--tty" | "--attach")),
            _ => false,
        },
        "lxc" | "incus" => matches!(sub(), Some("exec" | "shell" | "console")),
        "gcloud" => has("ssh"),
        "aws" => has("ssm") && has("start-session") || has("ecs") && has("execute-command"),
        "az" => sub() == Some("ssh"),
        "vagrant" | "colima" | "minikube" | "tsh" | "fly" | "flyctl" => sub() == Some("ssh"),
        "multipass" => matches!(sub(), Some("shell" | "exec")),
        "limactl" => matches!(sub(), Some("shell")),
        "orbctl" => matches!(sub(), Some("shell" | "run" | "ssh")),
        // `orb` alone or with a command runs it in the Linux machine.
        "orb" => !matches!(
            sub(),
            Some(
                "start" | "stop" | "restart" | "status" | "list" | "ls" | "create" | "delete" | "rm" | "info"
                    | "config" | "update" | "version" | "help" | "default" | "logs" | "pull" | "push" | "clone"
                    | "rename" | "export" | "import" | "docker" | "k8s" | "reset"
            )
        ),
        _ => false,
    }
}

/// Whether a program named `name` may print what another machine prints,
/// when its arguments cannot be read: docker, kubectl and the like count.
pub fn is_remote_name(name: &str) -> bool {
    let base = name.rsplit('/').next().unwrap_or(name);
    is_remote(&[name.to_string()])
        || matches!(
            base,
            "docker" | "podman" | "nerdctl" | "finch" | "kubectl" | "oc" | "lxc" | "incus" | "gcloud" | "aws" | "vagrant"
                | "colima" | "multipass" | "limactl" | "orbctl" | "tsh" | "docker-compose" | "podman-compose"
        )
}
