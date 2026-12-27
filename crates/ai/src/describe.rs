//! What Sortwren can promise about each provider, and what it cannot.
//! Facts come from the providers' own pages, checked on 26 December 2026, and
//! what they say about training on 27 December 2026.

use serde::Serialize;
use sortwren_core::model::AiProvider;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderInfo {
    pub name: String,
    pub host: String,
    /// What has to be true of the user's account so that, by its own terms, the
    /// provider may be used and does not train on mail. Sortwren cannot see any
    /// of it, so the user confirms it before mail is sent.
    pub conditions: Vec<String>,
    pub conditions_url: String,
    /// Controls that are part of every request, in plain words.
    pub enforced: Vec<String>,
    /// What Sortwren cannot control or see, in plain words.
    pub limits: Vec<String>,
    /// How long the provider may keep a request.
    pub retention: String,
    pub policy_url: String,
    pub keys_url: String,
    pub default_fast_model: String,
    pub default_writing_model: String,
}

const DIRECT: &str = "Requests go straight from this computer to the provider, under your own key.";
const NO_TOOLS: &str =
    "The AI gets no tools, so it cannot open links, send mail or change your mailbox.";

pub(crate) fn name(provider: AiProvider) -> &'static str {
    match provider {
        AiProvider::Openai => "OpenAI",
        AiProvider::Anthropic => "Anthropic",
        AiProvider::Gemini => "Google Gemini",
        AiProvider::Openrouter => "OpenRouter",
    }
}

pub(crate) fn host(provider: AiProvider) -> &'static str {
    match provider {
        AiProvider::Openai => "api.openai.com",
        AiProvider::Anthropic => "api.anthropic.com",
        AiProvider::Gemini => "generativelanguage.googleapis.com",
        AiProvider::Openrouter => "openrouter.ai",
    }
}

/// The conditions, and the page they come from.
fn conditions(provider: AiProvider) -> (&'static [&'static str], &'static str) {
    match provider {
        AiProvider::Openai => (
            &[
                "Sharing inputs and outputs with OpenAI is off for this key's organisation.",
                "The organisation has Zero Data Retention or Modified Abuse Monitoring. Without one of them, OpenAI may use what you send to train its safety systems.",
            ],
            "https://help.openai.com/en/articles/5722486-how-your-data-is-used-to-improve-model-performance",
        ),
        AiProvider::Anthropic => (
            &["You have not allowed Anthropic to use this account's data for training."],
            "https://privacy.claude.com/en/articles/7996868-is-my-data-used-for-model-training",
        ),
        AiProvider::Gemini => (
            &[
                "This key belongs to a Google Cloud project with active billing. Without it, Google uses what you send to improve its products, and people may read it.",
                "The project is not in the Gemini API Contributor Tier, which allows Google the same.",
                "You are 18 or older.",
                "You use it for work or business, not for private mail. Google's terms say \"not for consumer use\".",
            ],
            "https://aistudio.google.com/docs/terms",
        ),
        AiProvider::Openrouter => (
            &[
                "In your OpenRouter privacy settings, the use of your inputs and outputs by OpenRouter is off.",
            ],
            "https://openrouter.ai/docs/guides/privacy/data-collection",
        ),
    }
}

pub fn describe(provider: AiProvider) -> ProviderInfo {
    let (conditions, conditions_url) = conditions(provider);
    let (enforced, limits, retention, policy_url, keys_url, fast, writing): (
        &[&str],
        &[&str],
        _,
        _,
        _,
        _,
        _,
    ) = match provider {
        AiProvider::Openai => (
            &["Every request tells OpenAI not to save it, or the answer, as response history."],
            &[
                "OpenAI may still keep requests and answers for up to 30 days to check for abuse. Sortwren cannot switch that off.",
                "OpenAI says it does not train its models on this data unless the owner of the OpenAI account has agreed to share it. Sortwren cannot see or change that setting.",
                "OpenAI says it may use what a limited group of customers sends to train and test its safety systems, and that this needs no opt-in. It leaves out organisations with modified retention.",
            ],
            "OpenAI may keep this for up to 30 days to check for abuse.",
            "https://developers.openai.com/api/docs/guides/your-data",
            "https://platform.openai.com/api-keys",
            "gpt-6-luna",
            "gpt-6.1-terra",
        ),
        AiProvider::Anthropic => (
            &[],
            &[
                "Anthropic has no privacy setting for single requests, so there is none for Sortwren to switch on.",
                "Anthropic says it deletes requests and answers within 30 days. If its safety checks flag something, it may keep the content for up to 2 years and the safety scores for up to 7 years.",
                "Anthropic says it does not train its models on this data by default. The exceptions are feedback you send it and data you allow it to use. Sortwren cannot see or change the settings in your Anthropic account.",
            ],
            "Anthropic says it deletes this within 30 days, or within 2 years if its safety checks flag it.",
            "https://privacy.claude.com/en/articles/7996866-how-long-do-you-store-my-organization-s-data",
            "https://platform.claude.com/settings/keys",
            "claude-haiku-5-5",
            "claude-sonnet-5-6",
        ),
        AiProvider::Gemini => (
            &["Every request tells Google not to save it, or the answer, as conversation history."],
            &[
                "Without billing, Google may use your mail to improve its products, and people at Google may read it. No request setting turns that off.",
                "The same goes for projects in the Gemini API Contributor Tier, also with billing.",
                "Sortwren cannot see your project's billing or tier, so it relies on your answer.",
                "With billing, Google says it does not use this data to improve its products. It still keeps it for 55 days to check for abuse, and Sortwren cannot switch that off.",
                "Google's terms say you must be 18 or older, and that this service is for professional or business purposes, \"not for consumer use\".",
            ],
            "With billing, Google keeps this for 55 days to check for abuse.",
            "https://aistudio.google.com/docs/terms",
            "https://aistudio.google.com/api-keys",
            "gemini-3.5-flash-lite",
            "gemini-helium",
        ),
        AiProvider::Openrouter => (
            &[
                "Every request allows only AI companies that OpenRouter lists as not collecting your data.",
                "Every request allows only services that OpenRouter lists as zero retention.",
                "A service that cannot follow every setting in the request is not used.",
                "Requests do not name Sortwren, and ask OpenRouter to keep the app out of its public listings.",
            ],
            &[
                "OpenRouter's zero retention list can include \"Safety Retention\" services, which may keep requests to prevent abuse. To rule them out, choose \"ZDR only\" in your OpenRouter privacy settings. Sortwren cannot choose it for you.",
                "OpenRouter says its privacy labels are not a definitive source, so the policy of the company that runs the model still matters.",
                "OpenRouter says it does not store requests or answers unless you turn on logging or data sharing in your account. Sortwren cannot change those settings.",
                "OpenRouter keeps details such as token counts, and sorts a small sample of requests into anonymous topics.",
            ],
            "OpenRouter says it does not store this unless you turned on logging or data sharing. The company running the model may keep it for safety checks.",
            "https://openrouter.ai/docs/guides/privacy/data-collection",
            "https://openrouter.ai/settings/keys",
            "anthropic/claude-haiku-5.5",
            "anthropic/claude-sonnet-5.6",
        ),
    };
    ProviderInfo {
        name: name(provider).into(),
        host: host(provider).into(),
        conditions: conditions.iter().map(ToString::to_string).collect(),
        conditions_url: conditions_url.into(),
        enforced: enforced
            .iter()
            .chain(&[DIRECT, NO_TOOLS])
            .map(ToString::to_string)
            .collect(),
        limits: limits.iter().map(ToString::to_string).collect(),
        retention: retention.into(),
        policy_url: policy_url.into(),
        keys_url: keys_url.into(),
        default_fast_model: fast.into(),
        default_writing_model: writing.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [AiProvider; 4] = [
        AiProvider::Openai,
        AiProvider::Anthropic,
        AiProvider::Gemini,
        AiProvider::Openrouter,
    ];

    #[test]
    fn defaults_match_the_researched_models() {
        let models: Vec<_> = ALL
            .map(describe)
            .into_iter()
            .map(|i| (i.default_fast_model, i.default_writing_model))
            .collect();
        let expected = [
            ("gpt-6-luna", "gpt-6.1-terra"),
            ("claude-haiku-5-5", "claude-sonnet-5-6"),
            ("gemini-3.5-flash-lite", "gemini-helium"),
            ("anthropic/claude-haiku-5.5", "anthropic/claude-sonnet-5.6"),
        ]
        .map(|(a, b)| (a.to_string(), b.to_string()));
        assert_eq!(models, expected);
    }

    #[test]
    fn every_provider_has_conditions_that_name_their_source() {
        for provider in ALL {
            let info = describe(provider);
            assert!(!info.conditions.is_empty(), "{}", info.name);
            assert!(info.conditions_url.starts_with("https://"));
        }
        let all = |provider| describe(provider).conditions.join(" ");
        let gemini = all(AiProvider::Gemini);
        for needed in ["active billing", "Contributor Tier", "18 or older", "work"] {
            assert!(gemini.contains(needed), "{needed}");
        }
        let openai = all(AiProvider::Openai);
        for needed in ["Sharing", "Zero Data Retention", "safety systems"] {
            assert!(openai.contains(needed), "{needed}");
        }
        assert!(
            describe(AiProvider::Openai)
                .limits
                .iter()
                .any(|l| l.contains("safety systems") && l.contains("no opt-in"))
        );
    }

    #[test]
    fn retention_periods_are_stated() {
        assert!(describe(AiProvider::Openai).retention.contains("30 days"));
        assert!(
            describe(AiProvider::Anthropic)
                .retention
                .contains("30 days")
        );
        assert!(describe(AiProvider::Gemini).retention.contains("55 days"));
        assert!(
            describe(AiProvider::Openrouter)
                .retention
                .contains("may keep it")
        );
    }

    #[test]
    fn copy_never_claims_control_over_training_or_accounts() {
        for provider in ALL {
            let info = describe(provider);
            assert!(info.limits.iter().any(|l| l.contains("Sortwren cannot")));
            for line in &info.enforced {
                assert!(!line.to_lowercase().contains("train"), "{line}");
                assert!(!line.contains("guarantee"), "{line}");
            }
            for url in [&info.policy_url, &info.keys_url] {
                assert!(url.starts_with("https://"));
            }
        }
        // Anthropic has no request control, so none may be claimed.
        assert_eq!(describe(AiProvider::Anthropic).enforced, [DIRECT, NO_TOOLS]);
    }

    #[test]
    fn serialises_for_the_interface() {
        let json = serde_json::to_value(describe(AiProvider::Gemini)).unwrap();
        assert_eq!(json["defaultFastModel"], "gemini-3.5-flash-lite");
        assert_eq!(json["policyUrl"], "https://aistudio.google.com/docs/terms");
    }
}
