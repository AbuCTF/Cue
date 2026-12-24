//! DeepInfra. The key goes there and nowhere else.

use serde_json::{Value, json};
use std::sync::Arc;
use std::time::Duration;

const URL: &str = "https://api.deepinfra.com/v1/openai";
const MODEL: &str = "deepseek-ai/DeepSeek-V4.1-Flash-1214";
pub const NO_CONNECTION: &str = "Couldn't reach DeepInfra.";
const REFUSED: &str = "DeepInfra refused the key.";
const NO_CREDIT: &str = "The DeepInfra account has no credit.";

pub const TOO_SLOW: &str = "DeepInfra took too long.";
pub const CUT_OFF: &str = "DeepInfra's reply was cut off.";

/// True for a problem that asking again can't solve.
pub fn lasts(problem: &str) -> bool {
    matches!(problem, REFUSED | NO_CREDIT)
}

/// True only if the model stopped by itself. DeepInfra doesn't describe finish_reason, so the length counts as well.
/// How long a whole reply may take. 12,000 tokens took 50 seconds on 24 December 2026, so a long file needs more than the usual minute.
fn patience(most: u32) -> Duration {
    Duration::from_secs(if most >= 8000 { 180 } else { 60 })
}

fn finished(reply: &Value, most: u32) -> bool {
    reply["choices"][0]["finish_reason"] == "stop" && reply["usage"]["completion_tokens"].as_u64().is_none_or(|n| n < u64::from(most))
}

pub struct Model {
    http: reqwest::Client,
    key: String,
}

impl Model {
    pub fn new(key: String) -> Result<Arc<Self>, String> {
        // Opening a connection costs half a second or more, so idle ones are kept for the whole call.
        let http = reqwest::Client::builder()
            .pool_idle_timeout(Duration::from_secs(600))
            .timeout(Duration::from_secs(60))
            .http1_only()
            .https_only(true)
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|e| e.to_string())?;
        Ok(Arc::new(Self { http, key }))
    }

    /// Keeps five connections open. DeepInfra drops idle ones after 30 seconds or so. Uses no tokens.
    pub async fn stay_open(self: Arc<Self>) {
        loop {
            let touch = (0..5).map(|_| tokio::spawn(self.http.head(format!("{URL}/models")).send()));
            for t in touch.collect::<Vec<_>>() {
                let _ = t.await; // a failed one only means the next question opens its own
            }
            tokio::time::sleep(Duration::from_secs(20)).await;
        }
    }

    pub async fn ask(&self, system: &str, user: &str, most: u32) -> Result<String, String> {
        // During a call, too slow is the same as no connection.
        self.send(system, user, most).await.map(|(text, _)| text).map_err(|e| if e == TOO_SLOW { NO_CONNECTION.into() } else { e })
    }

    /// For lists, where something missing has to be noticed.
    /// The reply, and whether it is whole. False if the model had more to say than `most`.
    pub async fn ask_long(&self, system: &str, user: &str, most: u32) -> Result<(String, bool), String> {
        self.send(system, user, most).await
    }

    pub async fn ask_whole(&self, system: &str, user: &str, most: u32) -> Result<String, String> {
        self.send(system, user, most).await.and_then(|(text, finished)| if finished { Ok(text) } else { Err(CUT_OFF.into()) })
    }

    /// The reply, and whether it is finished.
    async fn send(&self, system: &str, user: &str, most: u32) -> Result<(String, bool), String> {
        let body = json!({
            "model": MODEL, "temperature": 0, "max_tokens": most, "reasoning_effort": "none",
            "messages": [{ "role": "system", "content": system }, { "role": "user", "content": user }],
        });
        // Error texts name the address, never the key.
        let reply = self.http.post(format!("{URL}/chat/completions")).bearer_auth(&self.key).json(&body).timeout(patience(most)).send().await.map_err(|e| if e.is_timeout() { TOO_SLOW } else { NO_CONNECTION })?;
        if !reply.status().is_success() {
            return Err(match reply.status().as_u16() {
                401 | 403 => REFUSED.into(),
                402 => NO_CREDIT.into(),
                429 => "DeepInfra's rate limit was reached.".into(),
                n => format!("DeepInfra answered {n}."),
            });
        }
        let v: Value = reply.json().await.map_err(|e| if e.is_timeout() { TOO_SLOW.into() } else { e.to_string() })?;
        v["choices"][0]["message"]["content"].as_str().map(|text| (text.to_string(), finished(&v, most))).ok_or_else(|| "DeepInfra sent an empty reply.".into())
    }

    /// Asks twice at the same moment and uses whichever answers first. In tests this took answers within
    /// 2 seconds from 51 to 65 of 68. The other reply is read to its end, so its connection stays open.
    pub async fn ask_fast(self: &Arc<Self>, system: Arc<str>, user: String, most: u32) -> Result<String, String> {
        let (tx, mut rx) = tokio::sync::mpsc::channel(2);
        for _ in 0..2 {
            let (me, tx, system, user) = (self.clone(), tx.clone(), system.clone(), user.clone());
            tokio::spawn(async move {
                let _ = tx.send(me.ask(&system, &user, most).await).await;
            });
        }
        drop(tx);
        let mut problem = String::new();
        while let Some(reply) = rx.recv().await {
            match reply {
                Ok(text) => return Ok(text),
                Err(e) => problem = e,
            }
        }
        Err(problem)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reply_that_was_cut_off_is_noticed() {
        let reply = |why: Value, tokens: u32| json!({ "choices": [{ "finish_reason": why }], "usage": { "completion_tokens": tokens } });
        assert!(finished(&reply("stop".into(), 99), 100));
        assert!(!finished(&reply("length".into(), 100), 100));
        assert!(!finished(&reply("stop".into(), 100), 100));
        assert!(!finished(&reply(Value::Null, 10), 100));
        assert!(!finished(&json!({}), 100));
    }
}
