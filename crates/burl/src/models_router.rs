use super::*;
use burl_harness::router::SignIn;

impl Workspace {
    pub(super) fn cancel_login(&mut self) {
        if self.models.signing || self.models.paste.is_some() {
            self.models.router.cancel();
            self.models.signing = false;
            self.models.paste = None;
            self.models.auth_id += 1;
            self.models.status = "Sign-in cancelled.".into();
        }
    }
    pub(in crate::workspace) fn remote_action(&mut self, key: &str, cx: &mut Context<Self>) {
        let router = self.models.router.clone();
        let account = router.account();
        match key {
            "B" | "T" => {
                self.cancel_login();
                if key == "B" {
                    self.preferences.local_only = !account.local
                } else {
                    self.preferences.free_only = !account.free
                }
                router.policy(self.preferences.local_only, self.preferences.free_only);
                if let Some(writer) = &self.writer {
                    let _ = writer.send(Some(self.preferences));
                }
                self.models.status = if self.preferences.local_only {
                    "Stay on this machine is on. OpenRouter is disabled."
                } else if self.preferences.free_only {
                    "Only zero-price models with no paid fallback."
                } else {
                    "Every remote step asks before sending."
                }
                .into();
            }
            "U" => {
                if let Some(db) = self.store.clone() {
                    let job = cx.background_spawn(async move { db.usage() });
                    cx.spawn(async move|this,cx|{
                        let result=job.await;
                        let _=this.update(cx,|this,cx|{
                            this.models.usage=Some(match result{
                                Ok(u)=>format!("{} requests · {} tokens in · {} out · USD {:.6} reported · {} unpriced",u.requests,u.input,u.output,u.spent,u.unreported),
                                Err(_)=>"Usage unavailable".into()
                            });
                            cx.notify();
                        });
                    }).detach();
                } else {
                    self.models.usage = Some("Local history is unavailable.".into());
                }
            }
            "X" => {
                self.cancel_login();
                router.cancel();
                self.remote_job(|r|{r.disconnect()?;Ok("Key removed from this computer. Manage or revoke the key on OpenRouter.".into())},cx)
            }
            _ if account.local => self.models.status = "Stay on this machine is on.".into(),
            "K" => self.remote_job(
                |r| {
                    r.refresh()?;
                    Ok("Key limit, balance and prices checked.".into())
                },
                cx,
            ),
            "M" => {
                let available = account
                    .models
                    .iter()
                    .filter(|p| !account.free || p.free())
                    .collect::<Vec<_>>();
                if !available.is_empty() {
                    let index = available
                        .iter()
                        .position(|p| Some(*p) == account.selected.as_ref())
                        .map_or(0, |i| (i + 1) % available.len());
                    router.choose(&available[index].name);
                    self.models.status =
                        "Type /model followed by a model ID to select it directly.".into();
                }
            }
            "P" if self.models.paste.is_some() => {
                let code = cx.read_from_clipboard().and_then(|item| item.text());
                let Some(login) = self.models.paste.take() else {
                    return;
                };
                self.finish_login(login, code, cx)
            }
            "O" | "P" => {
                self.cancel_login();
                self.models.auth_id += 1;
                let id = self.models.auth_id;
                self.models.signing = true;
                self.models.status = "Preparing sign-in…".into();
                let paste = key == "P";
                let job = cx.background_spawn(async move { SignIn::begin(&router, paste) });
                cx.spawn(async move|this,cx|{
                    let result=job.await;
                    let _=this.update(cx,|this,cx|{
                        if this.models.auth_id!=id{return}
                        match result{
                            Ok(login)=>{
                                cx.open_url(&login.url);
                                if paste{
                                    this.models.paste=Some(login);
                                    this.models.status="Copy the single-use code from OpenRouter. Choose Paste code here.".into();
                                }else{this.finish_login(login,None,cx)}
                            }
                            Err(e)=>{this.models.signing=false;this.models.status=e.to_string();}
                        }
                        cx.notify();
                    });
                }).detach();
            }
            _ => {}
        }
        cx.notify();
    }
    fn finish_login(&mut self, login: SignIn, code: Option<String>, cx: &mut Context<Self>) {
        self.remote_job(
            move |r| {
                login.finish(r, code)?;
                Ok("Connected. Each request shows the text and estimated cost first.".into())
            },
            cx,
        );
        self.models.status = "Finish sign-in in your browser. Esc cancels.".into();
    }
    fn remote_job(
        &mut self,
        work: impl FnOnce(&burl_harness::router::Router) -> anyhow::Result<String> + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        let router = self.models.router.clone();
        self.models.status = "Checking OpenRouter…".into();
        let id = self.models.auth_id;
        let job = cx.background_spawn(async move { work(&router) });
        cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |this, cx| {
                if this.models.auth_id == id {
                    this.models.signing = false;
                    this.models.status = result.unwrap_or_else(|e| e.to_string());
                    cx.notify();
                }
            });
        })
        .detach();
    }
}
