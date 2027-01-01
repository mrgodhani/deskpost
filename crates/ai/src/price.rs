//! Rough cost of a request, from list prices read on 26 December 2026.
//! OpenRouter's fee for buying credit is not included.

use deskpost_core::model::{AiProvider, AiTask};

struct Price {
    provider: AiProvider,
    model: &'static str,
    /// US dollars per million tokens.
    input: f64,
    output: f64,
    /// Longer requests are charged at a rate this table does not hold.
    max_input: u32,
}

const fn price(
    provider: AiProvider,
    model: &'static str,
    input: f64,
    output: f64,
    max_input: u32,
) -> Price {
    Price {
        provider,
        model,
        input,
        output,
        max_input,
    }
}

use AiProvider::{Anthropic, Gemini, Openai, Openrouter};

const PRICES: &[Price] = &[
    price(Openai, "gpt-6-luna", 0.10, 0.50, 272_000),
    price(Openai, "gpt-6.1-terra", 1.00, 5.00, 272_000),
    price(Openai, "gpt-6.2-sol", 2.00, 10.00, 272_000),
    price(Anthropic, "claude-haiku-5-5", 0.10, 0.50, 100_000),
    price(Anthropic, "claude-sonnet-5-6", 2.00, 10.00, u32::MAX),
    price(Anthropic, "claude-opus-5-6", 4.00, 20.00, u32::MAX),
    price(Gemini, "gemini-3.5-flash-lite", 0.30, 2.50, u32::MAX),
    price(Gemini, "gemini-helium", 1.50, 7.50, u32::MAX),
    price(
        Openrouter,
        "anthropic/claude-haiku-5.5",
        0.10,
        0.50,
        100_000,
    ),
    price(
        Openrouter,
        "anthropic/claude-sonnet-5.6",
        2.00,
        10.00,
        u32::MAX,
    ),
    price(Openrouter, "openai/gpt-6-luna", 0.10, 0.50, 272_000),
    price(Openrouter, "openai/gpt-6.2-sol", 2.00, 10.00, 272_000),
    price(
        Openrouter,
        "google/gemini-3.5-flash-lite",
        0.30,
        2.50,
        u32::MAX,
    ),
    price(Openrouter, "google/gemini-helium", 1.50, 7.50, u32::MAX),
];

/// An estimate, not a count: tokenisers differ between providers. About four
/// ASCII characters per token, and one token for any other character.
pub(crate) fn estimate_tokens(text: &str) -> u32 {
    let ascii = text.bytes().filter(u8::is_ascii).count();
    let other = text.chars().count() - ascii;
    u32::try_from(ascii.div_ceil(4) + other).unwrap_or(u32::MAX)
}

/// Assumed answer length including the model's own reasoning. Also an estimate.
fn typical_output(task: AiTask) -> u32 {
    match task {
        AiTask::Categorize => 200,
        AiTask::Summarize => 600,
        AiTask::DraftReply | AiTask::DraftMessage => 1_200,
    }
}

pub(crate) fn estimate_cost(
    provider: AiProvider,
    model: &str,
    task: AiTask,
    input_tokens: u32,
) -> Option<f64> {
    let p = PRICES
        .iter()
        .find(|p| p.provider == provider && p.model == model)?;
    (input_tokens <= p.max_input).then(|| {
        (f64::from(input_tokens) * p.input + f64::from(typical_output(task)) * p.output)
            / 1_000_000.0
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::describe::describe;

    #[test]
    fn every_default_model_has_a_price() {
        for provider in [Openai, Anthropic, Gemini, Openrouter] {
            let info = describe(provider);
            for model in [info.default_fast_model, info.default_writing_model] {
                assert!(
                    estimate_cost(provider, &model, AiTask::Summarize, 10).is_some(),
                    "{model}"
                );
            }
        }
    }

    #[test]
    fn cost_adds_input_and_typical_output() {
        // 1,000 x $1 + 1,200 x $5, per million.
        let cost = estimate_cost(Openai, "gpt-6.1-terra", AiTask::DraftReply, 1_000).unwrap();
        assert!((cost - 0.007).abs() < 1e-9, "{cost}");
    }

    #[test]
    fn unknown_models_and_long_requests_have_no_price() {
        assert_eq!(estimate_cost(Openai, "gpt-99", AiTask::Summarize, 10), None);
        // A known name under another provider is still unknown.
        assert_eq!(
            estimate_cost(Gemini, "gpt-6-luna", AiTask::Summarize, 10),
            None
        );
        assert_eq!(
            estimate_cost(Anthropic, "claude-haiku-5-5", AiTask::Summarize, 100_001),
            None
        );
    }

    #[test]
    fn token_estimate_counts_other_scripts_higher() {
        assert_eq!(estimate_tokens(""), 0);
        assert_eq!(estimate_tokens("abcdefgh"), 2);
        assert_eq!(estimate_tokens("日本語"), 3);
    }
}
