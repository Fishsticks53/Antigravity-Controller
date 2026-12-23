//! MCP surface of agyctl. Stage 1 exposes a single read-only tool, `agy_health`.

use rmcp::{ServerHandler, tool, tool_handler, tool_router};

use crate::agy;

#[derive(Clone)]
pub struct Agyctl {
    /// Path or name of the agy executable.
    agy: String,
}

impl Agyctl {
    pub fn new(agy: impl Into<String>) -> Self {
        Self { agy: agy.into() }
    }
}

#[tool_router]
impl Agyctl {
    #[tool(
        description = "Report the agy CLI version, whether it is signed in, and the models it offers. \
Read-only: runs `agy --version` and `agy models`. Returns JSON with ok, version, signed_in, models and problems."
    )]
    async fn agy_health(&self) -> String {
        tracing::info!(agy = %self.agy, "agy_health called");
        let health = agy::health(&self.agy).await;
        tracing::info!(
            ok = health.ok,
            problems = health.problems.len(),
            "agy_health done"
        );
        serde_json::to_string_pretty(&health).expect("Health serializes")
    }
}

#[tool_handler]
impl ServerHandler for Agyctl {}

#[cfg(test)]
mod tests {
    use super::*;
    use rmcp::{ServiceExt, model::CallToolRequestParams};

    /// Serve `Agyctl` over an in-memory pipe and connect a client to it.
    async fn connect(agy: &str) -> rmcp::service::RunningService<rmcp::RoleClient, ()> {
        let (server_io, client_io) = tokio::io::duplex(8192);
        let server = Agyctl::new(agy);
        tokio::spawn(async move {
            let running = server.serve(server_io).await.expect("server start");
            let _ = running.waiting().await;
        });
        ().serve(client_io).await.expect("client start")
    }

    #[tokio::test]
    async fn lists_only_agy_health_with_an_object_schema() {
        let client = connect("agyctl-test-no-such-binary").await;
        let tools = client.list_all_tools().await.unwrap();
        assert_eq!(tools.len(), 1, "{tools:?}");
        assert_eq!(tools[0].name, "agy_health");
        assert_eq!(
            tools[0].input_schema.get("type").and_then(|t| t.as_str()),
            Some("object")
        );
    }

    #[tokio::test]
    async fn agy_health_replies_with_json_even_when_agy_is_missing() {
        let client = connect("agyctl-test-no-such-binary").await;
        let res = client
            .call_tool(CallToolRequestParams::new("agy_health"))
            .await
            .unwrap();
        assert_ne!(res.is_error, Some(true));
        let text = &res.content[0].as_text().expect("text content").text;
        let v: serde_json::Value = serde_json::from_str(text).expect("tool reply is JSON");
        assert_eq!(v["ok"], false);
        assert_eq!(v["signed_in"], false);
        assert_eq!(v["problems"].as_array().unwrap().len(), 2);
    }
}
