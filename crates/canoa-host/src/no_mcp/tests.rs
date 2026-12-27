use core::time::Duration;
use std::sync::Mutex;

use coqui_transport::{Channel, Failure};
use serde_json::{Value, json};

use super::NoMcp;

/// A client that says one message after another and keeps what it is told.
#[derive(Default)]
struct Client {
    says: Mutex<Vec<Value>>,
    told: Mutex<Vec<Value>>,
}

impl Channel for Client {
    fn send(&self, message: &[u8]) -> Result<(), Failure> {
        let message = serde_json::from_slice(message).expect("json");
        self.told.lock().expect("not poisoned").push(message);
        Ok(())
    }

    fn receive(&self, _: Option<Duration>) -> Result<Option<Vec<u8>>, Failure> {
        let mut says = self.says.lock().expect("not poisoned");
        Ok((!says.is_empty()).then(|| says.remove(0).to_string().into_bytes()))
    }

    fn close(&self) {}

    fn set_max_message(&self, _: usize) {}
}

/// What the client is told after it sends `initialize` as request 7 and the agent answers `answers`.
fn told(none: bool, answers: &[Value]) -> Vec<Value> {
    let client = Client::default();
    client
        .says
        .lock()
        .expect("not poisoned")
        .push(json!({"jsonrpc": "2.0", "id": 7, "method": "initialize", "params": {}}));
    let channel = NoMcp::new(&client, none);
    channel.receive(None).expect("read");
    for answer in answers {
        channel.send(answer.to_string().as_bytes()).expect("sent");
    }
    client.told.into_inner().expect("not poisoned")
}

#[test]
fn the_answer_to_initialize_says_no_server_is_taken_in_either_version() {
    let v1 = json!({"jsonrpc": "2.0", "id": 7, "result": {"protocolVersion": 1,
        "agentCapabilities": {"loadSession": true, "mcpCapabilities": {"http": false, "sse": false}}}});
    let seen = told(true, core::slice::from_ref(&v1));
    assert_eq!(
        seen[0]["result"]["agentCapabilities"],
        json!({"loadSession": true, "mcpCapabilities": {"http": false, "sse": false, "stdio": false}})
    );
    let v2 = json!({"jsonrpc": "2.0", "id": 7, "result": {"protocolVersion": 2,
        "capabilities": {"session": {"close": {}, "mcp": {"stdio": {}}}}}});
    let seen = told(true, &[v2]);
    assert_eq!(
        seen[0]["result"]["capabilities"],
        json!({"session": {"close": {}}})
    );
    // An agent that takes servers is passed on as it answered, and so is every other message.
    assert_eq!(
        told(false, core::slice::from_ref(&v1)),
        core::slice::from_ref(&v1)
    );
    let other = json!({"jsonrpc": "2.0", "id": 8, "result": {"protocolVersion": 1}});
    let asking = json!({"jsonrpc": "2.0", "id": 7, "method": "session/request_permission"});
    let seen = told(true, &[asking.clone(), other.clone()]);
    assert_eq!(seen, [asking, other]);
}
