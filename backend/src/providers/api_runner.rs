use anyhow::{Context, Result, bail};
use reqwest::Client;
use serde_json::json;
use std::time::Duration;

use crate::models::ProviderConfig;

fn resolve_api_key(provider: &ProviderConfig, default_env: &str) -> Result<String> {
    let env_name = provider
        .api_key_env
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(default_env);
    std::env::var(env_name).with_context(|| {
        format!(
            "Environment variable `{env_name}` is not set. Export it before starting aPRocalypse or switch to a local CLI agent."
        )
    })
}

pub async fn run_api_prompt(provider: &ProviderConfig, system: &str, prompt: &str) -> Result<String> {
    let client = Client::builder()
        .timeout(Duration::from_secs(90))
        .build()?;

    match provider.kind.as_str() {
        "api_anthropic" => {
            let api_key = resolve_api_key(provider, "ANTHROPIC_API_KEY")?;
            let model = if provider.model.is_empty() {
                "claude-sonnet-4-20250514"
            } else {
                &provider.model
            };
            let url = provider
                .base_url
                .as_deref()
                .filter(|s| !s.is_empty())
                .unwrap_or("https://api.anthropic.com/v1/messages");

            let resp = client
                .post(url)
                .header("x-api-key", api_key)
                .header("anthropic-version", "2023-06-01")
                .json(&json!({
                    "model": model,
                    "max_tokens": 4096,
                    "system": system,
                    "messages": [{ "role": "user", "content": prompt }]
                }))
                .send()
                .await?;

            if !resp.status().is_success() {
                let body = resp.text().await.unwrap_or_default();
                bail!("Anthropic API error: {body}");
            }
            let data: serde_json::Value = resp.json().await?;
            let text = data["content"][0]["text"]
                .as_str()
                .unwrap_or("")
                .to_string();
            Ok(text)
        }
        "api_openai" => {
            let api_key = resolve_api_key(provider, "OPENAI_API_KEY")?;
            let model = if provider.model.is_empty() {
                "gpt-4.1"
            } else {
                &provider.model
            };
            let url = provider
                .base_url
                .as_deref()
                .filter(|s| !s.is_empty())
                .unwrap_or("https://api.openai.com/v1/chat/completions");

            let resp = client
                .post(url)
                .bearer_auth(api_key)
                .json(&json!({
                    "model": model,
                    "messages": [
                        { "role": "system", "content": system },
                        { "role": "user", "content": prompt }
                    ],
                    "temperature": 0.1
                }))
                .send()
                .await?;

            if !resp.status().is_success() {
                let body = resp.text().await.unwrap_or_default();
                bail!("OpenAI API error: {body}");
            }
            let data: serde_json::Value = resp.json().await?;
            let text = data["choices"][0]["message"]["content"]
                .as_str()
                .unwrap_or("")
                .to_string();
            Ok(text)
        }
        "api_gemini" => {
            let api_key = resolve_api_key(provider, "GEMINI_API_KEY")?;
            let model = if provider.model.is_empty() {
                "gemini-2.5-pro"
            } else {
                &provider.model
            };
            let url = format!(
                "https://generativelanguage.googleapis.com/v1beta/models/{model}:generateContent?key={api_key}"
            );
            let resp = client
                .post(&url)
                .json(&json!({
                    "system_instruction": { "parts": [{ "text": system }] },
                    "contents": [{ "parts": [{ "text": prompt }] }]
                }))
                .send()
                .await?;

            if !resp.status().is_success() {
                let body = resp.text().await.unwrap_or_default();
                bail!("Gemini API error: {body}");
            }
            let data: serde_json::Value = resp.json().await?;
            let text = data["candidates"][0]["content"]["parts"][0]["text"]
                .as_str()
                .unwrap_or("")
                .to_string();
            Ok(text)
        }
        "api_ollama" => {
            let base = provider
                .base_url
                .as_deref()
                .filter(|s| !s.is_empty())
                .unwrap_or("http://127.0.0.1:11434");
            let model = if provider.model.is_empty() {
                "qwen2.5-coder:14b"
            } else {
                &provider.model
            };
            let url = format!("{}/api/chat", base.trim_end_matches('/'));
            let resp = client
                .post(&url)
                .json(&json!({
                    "model": model,
                    "stream": false,
                    "messages": [
                        { "role": "system", "content": system },
                        { "role": "user", "content": prompt }
                    ]
                }))
                .send()
                .await?;
            if !resp.status().is_success() {
                let body = resp.text().await.unwrap_or_default();
                bail!("Ollama API error: {body}");
            }
            let data: serde_json::Value = resp.json().await?;
            let text = data["message"]["content"].as_str().unwrap_or("").to_string();
            Ok(text)
        }
        other => bail!("unsupported API provider kind: {other}"),
    }
}
