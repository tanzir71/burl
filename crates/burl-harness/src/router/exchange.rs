use super::*;
use crate::history::Store;
use burl_core::{
    answers::mask,
    model::{Prompt, WINDOW},
};

/// The only application data accepted by the remote prompt builder.
pub(crate) struct Excerpt<'a> {
    pub goal: &'a str,
    pub step: &'a str,
    pub command: &'a str,
    pub exit: i32,
    pub errors: &'a str,
    pub function: Option<&'a str>,
}
pub(crate) struct Text {
    pub instructions: &'static str,
    pub user: String,
    pub hidden: usize,
}
impl Excerpt<'_> {
    pub fn redact(&self, home: &str) -> Result<Text> {
        let mut hidden = 0;
        let mut clean = |text: &str| -> Result<String> {
            let (out, masked) = mask(text, home);
            hidden += masked.len();
            ensure!(
                mask(&out, home).1.is_empty(),
                "Review secrets before continuing"
            );
            Ok(out)
        };
        let errors = clean(self.errors)?;
        let command = clean(self.command)?;
        let goal = clean(self.goal)?;
        let step = clean(self.step)?;
        ensure!(
            command.lines().count() <= 1
                && command.len() <= 512
                && goal.len() <= 512
                && step.len() <= 512,
            "Use a short, single command"
        );
        let mut user = format!(
            "Goal: {goal}\nStep: {step}\nCommand: {command}\nExit: {}\nError:\n{}",
            self.exit,
            errors
                .lines()
                .take(40)
                .map(|s| s.chars().take(300).collect::<String>())
                .collect::<Vec<_>>()
                .join("\n")
        );
        let instructions = if let Some(f) = self.function {
            let function = clean(f)?;
            user.push_str("\nFunction:\n");
            user.push_str(&function);
            include_str!("../../../../prompts/fix.md").trim()
        } else {
            include_str!("../../../../prompts/explain.md").trim()
        };
        ensure!(
            user.len() <= 16000 && mask(&user, home).1.is_empty(),
            "Shorten the failing step or check it for secrets"
        );
        Ok(Text {
            instructions,
            user,
            hidden,
        })
    }
}
impl Text {
    pub fn prompt(&self) -> Prompt {
        let mut parts: [String; 7] = Default::default();
        parts[0] = self.instructions.to_owned();
        parts[6] = self.user.clone();
        let sizes = std::array::from_fn(|i| parts[i].len().div_ceil(3));
        Prompt {
            parts,
            sizes,
            hidden: self.hidden,
            trimmed: false,
            shortlist: vec![],
            request: String::new(),
            state: String::new(),
            output: String::new(),
        }
    }
}
pub(crate) struct Exchange {
    revision: u64,
    body: V,
    cache: bool,
    price: Price,
    budget: f64,
    pub preview: String,
    pub description: String,
    hidden: usize,
}
pub(crate) struct Receipt {
    pub content: String,
    pub details: String,
    pub cached: Option<u64>,
}
impl State {
    pub(super) fn reserve_free(&mut self, now: Instant) -> Result<()> {
        self.free_calls
            .retain(|t| now.duration_since(*t) < Duration::from_secs(60));
        ensure!(
            self.free_calls.len() < 20,
            "20 free requests in the last minute. Wait before sending another."
        );
        self.free_calls.push_back(now);
        Ok(())
    }
}
impl Router {
    pub(crate) fn preview(&self, text: &Text, thread: u64, explain: bool) -> Result<Exchange> {
        let revision = self.enabled()?;
        let a = self.account();
        let price = a.selected.context("Select an available OpenRouter model")?;
        ensure!(!a.free || price.free(), "Choose a free model");
        let cap = if explain { 512usize } else { 1792 };
        let bytes = text.instructions.len() + text.user.len();
        let estimate = bytes.div_ceil(3) + 16;
        ensure!(estimate + cap < WINDOW, "Use a shorter excerpt");
        let budget = (estimate as f64) * price.input + (cap as f64) * price.output + price.request;
        ensure!(
            budget <= a.balance.context("Connect OpenRouter first")?.remaining,
            "Not enough credit for this step"
        );
        let body = json!({"model":price.name, "session_id":format!("burl-{thread}"),
           "messages":text.prompt().messages(),"max_tokens":cap,"stream":false,
           "provider":{"require_parameters":true,"data_collection":"deny","allow_fallbacks":false,
              "sort":"price","max_price":{"prompt":price.input*1e6,"completion":price.output*1e6,"request":price.request}}});
        let preview = format!("System\n{}\n\nUser\n{}", text.instructions, text.user);
        let description = format!(
            "{} · ~{estimate} in, ≤{cap} out · {} masked · est. USD {budget:.6}",
            price.name, text.hidden
        );
        Ok(Exchange {
            revision,
            body,
            price,
            preview,
            description,
            cache: explain,
            budget,
            hidden: text.hidden,
        })
    }
    pub(crate) fn send(&self, x: Exchange, store: Option<&Store>) -> Result<Receipt> {
        let _worker = self.worker.lock().unwrap();
        self.check(x.revision)?;
        ensure!(self.connected(), "OpenRouter is off");
        let key = self.key()?;
        let mut balance =
            Balance::checked(&self.call(x.revision, "key", Some(&key), None, false)?)?;
        ensure!(
            x.budget <= balance.remaining,
            "Credit changed. Review usage first."
        );
        {
            let mut s = self.inner.lock().unwrap();
            ensure!(
                s.revision == x.revision
                    && s.account.selected.as_ref() == Some(&x.price)
                    && (!s.account.free || x.price.free()),
                "Review this step again"
            );
            if x.price.free() {
                s.reserve_free(Instant::now())?;
            }
        }
        let data = self.call(
            x.revision,
            "chat/completions",
            Some(&key),
            Some(&x.body),
            x.cache,
        )?;
        let u = &data["usage"];
        let input = u["prompt_tokens"].as_u64().unwrap_or_default();
        let output = u["completion_tokens"].as_u64().unwrap_or_default();
        let cost = u["cost"].as_f64().filter(|v| *v >= 0.);
        let cached = u["prompt_tokens_details"]["cached_tokens"].as_u64();
        if let Some(db) = store {
            db.charge(&x.price.name, input, output, cost);
        }
        let paid = if let Some(n) = cost {
            balance.usage += n;
            balance.remaining = (balance.remaining - n).max(0.);
            format!("USD {n:.6}")
        } else {
            "cost unreported".into()
        };
        let mut s = self.inner.lock().unwrap();
        ensure!(
            s.revision == x.revision,
            "Settings changed during the request"
        );
        s.account.balance = Some(balance);
        let details = format!(
            "{} · {input} tokens sent · {} masked · {paid}",
            x.price.name, x.hidden
        );
        let choice = &data["choices"][0];
        ensure!(
            choice["finish_reason"] != "length" && choice["finish_reason"] != "error",
            "Incomplete reply · {details}"
        );
        let content = choice["message"]["content"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .context("Empty OpenRouter answer")?
            .to_string();
        Ok(Receipt {
            content,
            details,
            cached,
        })
    }
}
