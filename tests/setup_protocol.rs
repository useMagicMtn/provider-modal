//! Verify setup routing against the actual executable without a Modal account.
#![cfg(all(unix, feature = "plugin"))]
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    os::unix::fs::PermissionsExt,
    process::{Command, Stdio},
};

#[test]
fn configuration_and_verification_are_explicit_workload_startup_is_local() {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!(
        "magicmtn-modal-setup-{}-{stamp}",
        std::process::id()
    ));
    std::fs::create_dir(&root).unwrap();
    struct Cleanup(std::path::PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let _cleanup = Cleanup(root.clone());
    let secret_file = root.join("proxy.json");
    std::fs::write(
        &secret_file,
        r#"{"MODAL_PROXY_TOKEN_ID":"wk-fixture","MODAL_PROXY_TOKEN_SECRET":"ws-fixture"}"#,
    )
    .unwrap();
    let log = root.join("calls");
    let python = root.join("python");
    let script = r#"#!/bin/sh
IFS= read -r payload || test -n "$payload"
case "$payload" in
 *'"operation":"configure"'*)
  printf 'configure\n' >> '__LOG__'
  printf '%s\n' '{"account":"ap-Fixture","configuration":{"MAGICMTN_MODAL_APP":"fixture","MAGICMTN_MODAL_APP_ID":"ap-Fixture"}}' ;;
 *'"operation":"verify_account"'*)
  printf 'verify\n' >> '__LOG__'
  printf '%s\n' '"ap-Fixture"' ;;
 *'"operation":"models_list"'*)
  printf 'models-list\n' >> '__LOG__'
  printf '%s\n' '[{"model":{"id":"org/synthetic-chat","name":"Synthetic chat","context_window":4096,"max_tokens":1024},"deployment_required":false}]' ;;
 *'"operation":"infer"'*)
  case "$payload" in *'"MODAL_TOKEN_ID"'*) exit 1 ;; esac
  case "$payload" in *'"MODAL_PROXY_TOKEN_ID":"wk-fixture"'*) ;; *) exit 1 ;; esac
  printf 'infer\n' >> '__LOG__'
  printf '%s\n' '{"model":"resolved","choices":[{"message":{"role":"assistant","content":"hello"},"finish_reason":"stop"}],"usage":{"total_tokens":2}}' ;;
 *'"operation":"endpoint_create"'*|*'"operation":"endpoint_status"'*)
  printf 'deployment\n' >> '__LOG__'
  printf '%s\n' '{"resource":{"provider_id":"__ENDPOINT__"},"model":"moonshotai/Kimi-K3","inference_model":"endpoint:__ENDPOINT__","state":"ready","ready_replicas":null}' ;;
 *'"operation":"endpoint_delete"'*)
  printf 'delete\n' >> '__LOG__'
  printf '%s\n' 'null' ;;
 *'"operation":"infer_endpoint"'*)
  case "$payload" in *'"MODAL_PROXY_TOKEN_ID"'*) exit 1 ;; esac
  case "$payload" in *'"MODAL_TOKEN_ID":"fixture"'*) ;; *) exit 1 ;; esac
  printf 'managed-infer\n' >> '__LOG__'
  printf '%s\n' '{"model":"managed-model","choices":[{"message":{"role":"assistant","content":"managed hello"},"finish_reason":"stop"}]}' ;;
 *'"operation":"terminate"'*)
  printf 'terminate\n' >> '__LOG__'
  printf '%s\n' 'null' ;;
 *) exit 1 ;;
esac
"#.replace("__LOG__", &log.to_string_lossy().replace('\'', "'\\''")).replace("__ENDPOINT__", &format!("ep-{}", "A".repeat(22)));
    std::fs::write(&python, script).unwrap();
    std::fs::set_permissions(&python, std::fs::Permissions::from_mode(0o755)).unwrap();
    let executable = std::env::var_os("MAGICMTN_TEST_PROVIDER")
        .or_else(|| {
            option_env!("CARGO_BIN_EXE_magicmtn-provider-modal").map(std::ffi::OsString::from)
        })
        .expect("provider executable required");
    let startup = |credential, verify| json!({"id":1,"protocol_version":2,"provider":"modal","credential":credential,"verify_account":verify});
    let credential = json!({"MODAL_TOKEN_ID":"fixture","MODAL_TOKEN_SECRET":"fixture"});
    let mut command = Command::new(executable);
    command
        .env_clear()
        .env("MAGICMTN_MODAL_PYTHON", &python)
        .env(
            "MAGICMTN_MODAL_INFERENCE_URL",
            "https://fixture.modal.run/v1",
        )
        .env("MAGICMTN_MODAL_INFERENCE_SECRET_FILE", &secret_file)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped());
    let exchange = |child: &mut std::process::Child, input: Value| -> Value {
        writeln!(child.stdin.as_mut().unwrap(), "{input}").unwrap();
        let mut output = String::new();
        BufReader::new(child.stdout.as_mut().unwrap())
            .read_line(&mut output)
            .unwrap();
        serde_json::from_str(&output).unwrap()
    };
    let mut discovery = command.spawn().unwrap();
    let manifest = exchange(&mut discovery, startup(Value::Null, false));
    let capabilities = &manifest["outcome"]["ok"]["value"]["capabilities"];
    assert!(capabilities["setup"].is_object());
    assert_eq!(capabilities["egress"], true);
    assert!(
        capabilities["sandbox_operations"]
            .as_array()
            .unwrap()
            .contains(&json!("create"))
    );
    assert_eq!(
        manifest["outcome"]["ok"]["value"]["capabilities"]["inference_tasks"],
        json!(["chat"])
    );
    assert_eq!(
        manifest["outcome"]["ok"]["value"]["capabilities"]["inference_deployment_operations"],
        json!(["create", "status", "delete"])
    );
    assert!(
        manifest["outcome"]["ok"]["value"]["capabilities"]["setup"]["options"]["state_directory"]
            .is_object()
    );
    assert!(
        manifest["outcome"]["ok"]["value"]["capabilities"]["setup"]["options"]
            .get("model")
            .is_none()
    );
    let choices = &manifest["outcome"]["ok"]["value"]["capabilities"]["inference_models"];
    assert!(choices.is_null());
    assert_eq!(
        manifest["outcome"]["ok"]["value"]["capabilities"]["inference_model_discovery"],
        true
    );
    assert!(
        manifest["outcome"]["ok"]["value"]["capabilities"]
            .get("default_model")
            .is_none()
    );
    assert!(discovery.wait().unwrap().success());
    assert!(!log.exists());

    let mut provider = command.spawn().unwrap();
    assert_eq!(
        exchange(&mut provider, startup(credential.clone(), false))["outcome"]["ok"]["kind"],
        "description"
    );
    assert!(
        !log.exists(),
        "normal startup must not verify or configure an account"
    );
    let operation = |id, name, arguments| json!({"id":id,"protocol_version":2,"provider":"modal","operation":{"name":name,"arguments":arguments}});
    let catalog = exchange(
        &mut provider,
        operation(20, "inference_models_list", Value::Null),
    );
    assert_eq!(catalog["outcome"]["ok"]["kind"], "inference_models");
    assert_eq!(
        catalog["outcome"]["ok"]["value"][0]["model"]["id"],
        "org/synthetic-chat"
    );
    let configured = exchange(
        &mut provider,
        operation(
            2,
            "provider_configure",
            json!({"options":{"app":"fixture"}}),
        ),
    );
    assert_eq!(
        configured["outcome"]["ok"]["value"]["account"],
        "ap-Fixture"
    );
    let terminated = exchange(
        &mut provider,
        operation(
            3,
            "sandbox_terminate",
            json!({"sandbox":{"provider_id":"sb-Fixture","status":null,"create_time_ms":null,"metadata":null}}),
        ),
    );
    assert_eq!(terminated["outcome"]["ok"]["kind"], "done");
    let inferred = exchange(
        &mut provider,
        operation(
            4,
            "infer",
            json!({"request": {
                "model": {"model":"test","provider":"modal","version":null,"parameters":null},
                "task":"chat","input":{"messages":[{"role":"user","content":"Hi"}]}
            }}),
        ),
    );
    assert_eq!(inferred["outcome"]["ok"]["kind"], "inference");
    assert_eq!(inferred["outcome"]["ok"]["value"]["model"], "resolved");
    assert_eq!(
        inferred["outcome"]["ok"]["value"]["output"]["message"]["content"],
        "hello"
    );
    let endpoint = format!("ep-{}", "A".repeat(22));
    let deployment = exchange(
        &mut provider,
        operation(
            5,
            "inference_deployment_create",
            json!({"spec":{
                "name":"example", "model":"moonshotai/Kimi-K3", "configuration":{}
            }}),
        ),
    );
    assert_eq!(
        deployment["outcome"]["ok"]["value"]["resource"]["provider_id"],
        endpoint
    );
    let resource = json!({"provider_id":endpoint});
    let status = exchange(
        &mut provider,
        operation(
            6,
            "inference_deployment_status",
            json!({"resource":resource}),
        ),
    );
    assert_eq!(status["outcome"]["ok"]["value"]["state"], "ready");
    let managed = exchange(
        &mut provider,
        operation(
            7,
            "infer",
            json!({"request":{
                "model":{"model":format!("endpoint:{endpoint}"),"provider":"modal","version":null,"parameters":null},
                "task":"chat","input":{"messages":[{"role":"user","content":"Hi"}]}
            }}),
        ),
    );
    assert_eq!(
        managed["outcome"]["ok"]["value"]["output"]["message"]["content"],
        "managed hello"
    );
    let deleted = exchange(
        &mut provider,
        operation(
            8,
            "inference_deployment_delete",
            json!({"resource":resource}),
        ),
    );
    assert_eq!(deleted["outcome"]["ok"]["kind"], "done");
    exchange(&mut provider, operation(9, "shutdown", Value::Null));
    assert!(provider.wait().unwrap().success());
    assert_eq!(
        std::fs::read_to_string(&log).unwrap(),
        "models-list\nconfigure\nterminate\ninfer\ndeployment\ndeployment\nmanaged-infer\ndelete\n"
    );

    let mut verification = command.spawn().unwrap();
    let verified = exchange(&mut verification, startup(credential, true));
    assert_eq!(verified["outcome"]["ok"]["kind"], "verified_account");
    assert_eq!(verified["outcome"]["ok"]["value"], "ap-Fixture");
    assert!(verification.wait().unwrap().success());
    assert_eq!(
        std::fs::read_to_string(&log).unwrap(),
        "models-list\nconfigure\nterminate\ninfer\ndeployment\ndeployment\nmanaged-infer\ndelete\nverify\n"
    );
}

#[test]
fn diagnostics_cross_the_executable_boundary_and_legacy_frames_remain_compatible() {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!("modal-failure-{}-{stamp}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    let adapter = root.join("adapter");
    std::fs::write(&adapter,r#"#!/bin/sh
/bin/cat >/dev/null
printf '%s\n' '{"failure":{"error":{"code":"upstream_unavailable","retryable":false,"message":"Capacity exhausted"},"diagnostics":{"reason":"rate_limited","upstream_status":429,"retry_after_ms":15000,"action":"Reduce concurrency","context":{}}}}'
"#).unwrap();
    std::fs::set_permissions(&adapter, std::fs::Permissions::from_mode(0o755)).unwrap();
    let executable = std::env::var_os("MAGICMTN_TEST_PROVIDER")
        .or_else(|| {
            option_env!("CARGO_BIN_EXE_magicmtn-provider-modal").map(std::ffi::OsString::from)
        })
        .unwrap();
    fn exchange(child: &mut std::process::Child, frame: Value) -> Value {
        let input = child.stdin.as_mut().unwrap();
        writeln!(input, "{frame}").unwrap();
        input.flush().unwrap();
        let mut line = String::new();
        BufReader::new(child.stdout.as_mut().unwrap())
            .read_line(&mut line)
            .unwrap();
        serde_json::from_str(&line).unwrap()
    }
    for protocol in [2, 4] {
        let mut child = Command::new(&executable)
            .env_clear()
            .env("MAGICMTN_MODAL_PYTHON", &adapter)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let startup = exchange(
            &mut child,
            json!({"id":1,"protocol_version":protocol,"provider":"modal","credential":{"MODAL_TOKEN_ID":"fixture","MODAL_TOKEN_SECRET":"fixture"},"verify_account":false}),
        );
        assert_eq!(startup["protocol_version"], protocol);
        let response = exchange(
            &mut child,
            json!({"id":2,"protocol_version":protocol,"provider":"modal","operation":{"name":"sandbox_terminate","arguments":{"sandbox":{"provider_id":"sb-Fixture","status":null,"create_time_ms":null,"metadata":null}}}}),
        );
        if protocol == 4 {
            assert_eq!(
                response["outcome"]["failure"]["diagnostics"]["upstream_status"],
                429
            );
            assert_eq!(
                response["outcome"]["failure"]["diagnostics"]["retry_after_ms"],
                15000
            );
            assert_eq!(
                response["outcome"]["failure"]["diagnostics"]["context"]["operation"],
                "terminate"
            );
        } else {
            assert_eq!(
                response["outcome"]["error"]["message"],
                "Capacity exhausted"
            );
            assert!(!response.to_string().contains("diagnostics"));
        }
        drop(child.stdin.take());
        assert!(child.wait().unwrap().success());
    }
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn full_context_frames_reach_dispatch_without_starting_the_adapter() {
    let executable = std::env::var_os("MAGICMTN_TEST_PROVIDER")
        .or_else(|| {
            option_env!("CARGO_BIN_EXE_magicmtn-provider-modal").map(std::ffi::OsString::from)
        })
        .expect("provider executable required");
    let mut child = Command::new(executable)
        .env_clear()
        .env("MAGICMTN_MODAL_PYTHON", "/adapter-must-not-start")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let startup = json!({"id":1,"protocol_version":4,"provider":"modal",
        "credential":{"MODAL_TOKEN_ID":"fixture","MODAL_TOKEN_SECRET":"fixture"},
        "verify_account":false});
    let request = json!({"id":2,"protocol_version":4,"provider":"modal",
        "operation":{"name":"infer","arguments":{"request":{"task":"frame-check",
            "model":{"model":"fixture","parameters":{}},
            "input":{"messages":[{"role":"user","content":"context ".repeat(700_000)}]}}}}});
    let bytes = serde_json::to_vec(&request).unwrap();
    assert!(bytes.len() > 4 * 1024 * 1024);
    let mut input = child.stdin.take().unwrap();
    writeln!(input, "{startup}").unwrap();
    input.write_all(&bytes).unwrap();
    input.write_all(b"\n").unwrap();
    drop(input);
    let result = child.wait_with_output().unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let replies: Vec<Value> = String::from_utf8(result.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(replies.len(), 2);
    assert_eq!(replies[1]["id"], 2);
    let outcome = &replies[1]["outcome"];
    let code = outcome["error"]["code"]
        .as_str()
        .or_else(|| outcome["failure"]["error"]["code"].as_str());
    assert_eq!(code, Some("unsupported_operation"));
}
