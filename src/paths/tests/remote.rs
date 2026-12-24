use super::*;

fn args(line: &str) -> Vec<String> {
    line.split_whitespace().map(String::from).collect()
}

#[test]
fn remote_programs() {
    for line in [
        "ssh host",
        "/usr/bin/ssh -p 22 host",
        "mosh-client",
        "mosh host",
        "et host",
        "telnet host",
        "nsenter -t 1",
        "autossh host",
        "sshpass -p x ssh host",
        "docker exec -it c sh",
        "docker --context prod exec c ls",
        "docker run -it --rm alpine",
        "docker run --rm -e A=1 -it alpine",
        "docker attach c",
        "docker logs -f c",
        "docker compose exec web sh",
        "docker compose run web",
        "docker-compose logs",
        "docker container exec c ls",
        "podman exec c ls",
        "podman machine ssh",
        "kubectl exec -it pod -- sh",
        "kubectl -n prod logs pod",
        "kubectl run x --image=alpine -it",
        "oc rsh pod",
        "oc exec pod -- ls",
        "lxc exec c -- bash",
        "incus shell c",
        "gcloud compute ssh vm",
        "aws ssm start-session --target i-1",
        "vagrant ssh",
        "colima ssh",
        "multipass shell",
        "limactl shell default",
        "lima",
        "orb",
        "orb -m ubuntu ls",
        "orbctl shell",
        "tsh ssh root@host",
        "sudo docker exec c ls",
        "sudo -u root ssh host",
        "env A=1 ssh host",
    ] {
        assert!(is_remote(&args(line)), "{line}");
    }
    for line in [
        "tmux",
        "screen",
        "vim",
        "cargo build",
        "sshd",
        "",
        "zsh",
        "docker build -t x .",
        "docker",
        "docker run -d nginx",
        "docker run -dit nginx",
        "docker run --rm alpine",
        "docker compose up --build",
        "docker compose run -d web",
        "docker ps",
        "kubectl apply -f k8s/x.yaml",
        "kubectl get pods",
        "kubectl run x --image=alpine",
        "gcloud builds submit",
        "aws s3 ls",
        "vagrant up",
        "orb start",
        "orbctl list",
        "tsh login",
        "sudo make install",
        "lxc list",
    ] {
        assert!(!is_remote(&args(line)), "{line}");
    }
    // Arguments that cannot be read: by name.
    assert!(is_remote_name("docker") && is_remote_name("ssh") && is_remote_name("kubectl"));
    assert!(!is_remote_name("make") && !is_remote_name("vim"));
}
