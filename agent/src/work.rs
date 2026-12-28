use anyhow::{Context, Result, bail};
use updater_link::{
    Action, AptChanges, AptPolicy, ImageChange, InstallPlan, Maintenance, Mode, Packages, Plan,
    Selection, Stack,
};

use crate::packages::{Operation, Transaction};
use crate::{Worker, compose, inventory, packages};

impl Worker {
    pub(super) async fn perform(
        &mut self,
        action: Action,
        stack: Option<Stack>,
        changes: &mut AptChanges,
        images: &mut Vec<ImageChange>,
    ) -> Result<String> {
        match action {
            Action::AgentUpdate(_) => bail!("Agent-Update ohne Übertragung."),
            Action::Scan
            | Action::Upgrade { .. }
            | Action::Preview { .. }
            | Action::Install { .. } => self.packages(action, changes).await,
            Action::ComposeScan | Action::ComposeUpdate { .. } | Action::ComposeMajor { .. } => {
                self.compose(action, images).await
            }
            Action::Inventory => {
                self.step("Pakete, Dienste und Stacks einlesen")?;
                self.report.inventory = Some(inventory::read().await);
                self.report.state.compose = if compose::installed() {
                    Some(compose::scan(None, |_| Ok(())).await?)
                } else {
                    None
                };
                Ok("Bestand aktualisiert.".into())
            }
            Action::StartService { unit } => {
                self.step(&format!("{unit} starten"))?;
                let result = inventory::start(&unit).await;
                self.report.inventory = Some(inventory::read().await);
                result
            }
            Action::StartStack { project, service } => {
                self.step(&format!("Container starten · {project}"))?;
                let result = compose::start(&project, service.as_deref()).await;
                self.report.state.compose = compose::scan(None, |_| Ok(())).await.ok();
                result
            }
            Action::Deploy { project } => {
                self.step(&format!("Stack bereitstellen · {project}"))?;
                let result = compose::deploy(&stack.context("Compose-Datei fehlt.")?).await;
                self.report.state.compose = compose::scan(None, |_| Ok(())).await.ok();
                result
            }
            Action::Maintenance(rule) => self.maintain(&rule, changes, images).await,
        }
    }

    async fn refresh(&mut self) -> Result<(Operation, Plan)> {
        self.step("Paketquellen aktualisieren")?;
        let platform = packages::refresh().await?;
        let op = platform.upgrade();
        self.report.os = platform.name;
        self.step("Updates und Abhängigkeiten prüfen")?;
        self.report.inventory = Some(inventory::read().await);
        let plan = op.simulate().await?;
        Ok((op, plan))
    }

    async fn packages(&mut self, action: Action, changes: &mut AptChanges) -> Result<String> {
        let approved = self.report.state.plan.take();
        let install = self.report.state.install.take();
        let (system, current) = self.refresh().await?;
        match action {
            Action::Scan => {
                let n = current.packages.updates.len();
                let removed = current.packages.removals.len();
                self.report.state.plan = Some(current);
                if removed > 0 {
                    return Ok(format!(
                        "APT · {n} zu installieren, {removed} zu entfernen."
                    ));
                }
                Ok(match n {
                    0 => "Keine Pakete zur Installation bereit.".to_owned(),
                    1 => "1 Paket zur Installation bereit.".to_owned(),
                    n => format!("{n} Pakete zur Installation bereit."),
                })
            }
            Action::Preview { package } => {
                self.report.state.plan = Some(current);
                let plan = Operation::Add(package.clone()).simulate().await?;
                let detail = format!("Installation von {package} vorbereitet.");
                self.report.state.install = Some(InstallPlan { package, plan });
                Ok(detail)
            }
            Action::Install { .. } => {
                self.report.state.plan = Some(current);
                let install = install.context("Installationsplan fehlt.")?;
                let op = Operation::Add(install.package.clone());
                let fresh = op.simulate().await?;
                if install.plan.packages != fresh.packages {
                    self.report.state.install = Some(InstallPlan {
                        package: install.package,
                        plan: fresh,
                    });
                    bail!("Paketstand geändert. Neue Installation prüfen.");
                }
                self.apply(&op, install.plan, None, changes).await
            }
            Action::Upgrade { apt, .. } => {
                let approved = approved.context("Kein Paketstand freigegeben.")?;
                if approved.packages != current.packages {
                    self.report.state.plan = Some(current);
                    bail!(
                        "Paketstand geändert. Nichts installiert. Neue Liste prüfen und erneut freigeben."
                    );
                }
                self.apply(&system, approved, Some(apt), changes).await
            }
            _ => unreachable!(),
        }
    }

    fn start(&mut self, op: &Operation, plan: Plan, step: &str) -> Result<Transaction> {
        // The pre-install hook reads the exact approval from state.json.
        // Never expose a partial upgrade plan as a manual full upgrade.
        self.report.state.plan = Some(plan);
        let started = self.step(step).and_then(|()| Transaction::start(op));
        if started.is_err() {
            self.report.state.plan = None;
        }
        started
    }

    async fn finish(&mut self, transaction: Transaction) -> Result<Packages> {
        let result = transaction.finish().await;
        let packages = self
            .report
            .state
            .plan
            .take()
            .context("Paketplan fehlt.")?
            .packages;
        result?;
        self.step("Paketstand kontrollieren")?;
        packages::verify(&packages).await?;
        Ok(packages)
    }

    async fn apply(
        &mut self,
        op: &Operation,
        plan: Plan,
        hooks: Option<AptPolicy>,
        changes: &mut AptChanges,
    ) -> Result<String> {
        if !plan.packages.removals.is_empty() && !hooks.is_some_and(|apt| apt.allow_removals) {
            self.report.state.plan = Some(plan);
            bail!(
                "Für dieses Update sind Paketentfernungen nötig. Sie sind in den Einstellungen deaktiviert."
            );
        }
        let transaction = self.start(op, plan, "Pakete installieren")?;
        let mut result = self.finish(transaction).await.map(|installed| {
            changes.updates = installed.updates;
            changes.removals = installed.removals;
            let n = changes.updates.len();
            match changes.removals.len() {
                0 if n == 1 => "1 Paket installiert und geprüft.".to_owned(),
                0 => format!("{n} Pakete installiert und geprüft."),
                removed => format!("APT · {n} installiert, {removed} entfernt und geprüft."),
            }
        });
        // After an attempted update, always run both enabled hooks independently.
        // Neither the second hook nor inventory refresh may mask the first error.
        if let Some(apt) = hooks {
            if apt.autoremove {
                result = append(result, self.autoremove(changes).await, "Autoremove");
            }
            if apt.autoclean {
                result = append(result, self.autoclean().await, "Autoclean");
            }
        }
        self.report.inventory = Some(inventory::read().await);
        if result.is_ok() {
            let refreshed = self.rescan().await;
            if let Err(error) = refreshed {
                result = append(result, Err(error), "Erneute Prüfung");
            }
        }
        result
    }

    async fn rescan(&mut self) -> Result<()> {
        let platform = packages::Platform::detect().await?;
        self.report.state.plan = Some(platform.upgrade().simulate().await?);
        self.report.os = platform.name;
        Ok(())
    }

    async fn autoremove(&mut self, changes: &mut AptChanges) -> Result<String> {
        self.step("Verwaiste Abhängigkeiten prüfen")?;
        let plan = Operation::Autoremove.simulate().await?;
        if !plan.packages.pending() {
            return Ok("keine verwaisten Pakete.".into());
        }
        let transaction = self.start(
            &Operation::Autoremove,
            plan,
            "Verwaiste Abhängigkeiten entfernen",
        )?;
        changes.orphans = self.finish(transaction).await?.removals;
        Ok(format!("{} entfernt.", changes.orphans.len()))
    }

    async fn autoclean(&mut self) -> Result<String> {
        self.step("Veraltete APT-Downloads löschen")?;
        packages::autoclean().await?;
        Ok("Cache bereinigt.".into())
    }

    async fn maintain(
        &mut self,
        rule: &Maintenance,
        changes: &mut AptChanges,
        images: &mut Vec<ImageChange>,
    ) -> Result<String> {
        let mut details = Vec::new();
        if let Some(scope) = &rule.packages {
            self.report.state.install = None;
            self.report.state.plan = None;
            let (system, full) = self.refresh().await?;
            let all = matches!(scope, Selection::All);
            let selected = if all {
                None
            } else {
                // Check and apply must agree on whether the requested subset
                // can be upgraded without touching excluded packages.
                match packages::selected(&full, scope).await {
                    Ok(selection) => selection,
                    Err(error) => {
                        self.report.state.plan = Some(full);
                        return Err(error);
                    }
                }
            };
            let pending = if all {
                full.packages.pending()
            } else {
                selected.is_some()
            };
            if rule.mode == Mode::Check || !pending {
                let count = selected.as_ref().map_or_else(
                    || if all { full.packages.updates.len() } else { 0 },
                    |(_, plan)| plan.packages.updates.len(),
                );
                let removed = if all { full.packages.removals.len() } else { 0 };
                self.report.state.plan = Some(full);
                details.push(if removed > 0 {
                    format!("APT · {count} zu installieren, {removed} zu entfernen.")
                } else {
                    format!("APT · {count} ausstehend.")
                });
            } else {
                let (op, plan) = selected.unwrap_or((system, full));
                details.push(self.apply(&op, plan, Some(rule.apt), changes).await?);
            }
        }
        if let Some(scope) = &rule.docker {
            if compose::installed() {
                match self.maintain_docker(scope, rule, images).await {
                    Ok(summary) => details.push(summary),
                    Err(error) => {
                        details.push(error.to_string());
                        bail!("{}", details.join(" "));
                    }
                }
            } else {
                self.report.state.compose = None;
                details.push("Docker nicht installiert.".into());
            }
        }
        Ok(details.join(" "))
    }

    async fn maintain_docker(
        &mut self,
        scope: &Selection,
        rule: &Maintenance,
        images: &mut Vec<ImageChange>,
    ) -> Result<String> {
        self.report.state.compose = None;
        self.step("Docker-Bestand einlesen")?;
        let mut plan = compose::scan(Some(scope), |s| self.step(s)).await?;
        let mut regular = 0;
        let mut major = 0;
        let mut incomplete = 0;
        for project in &plan.projects {
            incomplete += project
                .services
                .iter()
                .filter(|s| s.running > 0 && s.note.is_some())
                .count();
            for update in &project.updates {
                if update.major {
                    major += update.changes.len();
                } else {
                    regular += update.changes.len();
                }
            }
            if rule.mode == Mode::Apply
                && let Some(update) = compose::automatic(project, rule.allow_major)
            {
                compose::apply(project, &update, |s| self.step(s))
                    .await
                    .map_err(|error| anyhow::anyhow!("{}: {error}", project.name))?;
                images.extend(update.changes);
            }
        }
        if !images.is_empty() {
            self.step("Docker-Stand aktualisieren")?;
            plan = compose::scan(Some(scope), |s| self.step(s)).await?;
        }
        self.report.state.compose = Some(plan);
        if incomplete != 0 {
            bail!(
                "Docker · {incomplete} Dienste nicht vollständig geprüft. Hinweise im Docker-Tab."
            );
        }
        Ok(match rule.mode {
            Mode::Check => format!("Docker · Updates: {regular} regulär, {major} Major."),
            Mode::Apply if major > 0 && !rule.allow_major => {
                format!(
                    "Docker · {} aktualisiert, {major} Major offen.",
                    images.len()
                )
            }
            Mode::Apply => format!("Docker · {} aktualisiert.", images.len()),
        })
    }

    async fn compose(&mut self, action: Action, images: &mut Vec<ImageChange>) -> Result<String> {
        let previous = self.report.state.compose.take();
        if let Action::ComposeUpdate { plan } | Action::ComposeMajor { plan } = action {
            let (project, update) = previous
                .as_ref()
                .and_then(|p| p.proposal(plan, matches!(action, Action::ComposeMajor { .. })))
                .context("Keine passende Freigabe. Docker erneut prüfen.")?;
            compose::apply(project, update, |s| self.step(s))
                .await
                .map_err(|error| anyhow::anyhow!("{}: {error}", project.name))?;
            images.clone_from(&update.changes);
            self.step("Docker-Stand aktualisieren")?;
        }
        let current = compose::scan(Some(&Selection::All), |s| self.step(s)).await.map_err(|error| {
            if images.is_empty() {
                error
            } else {
                anyhow::anyhow!(
                    "Update installiert und geprüft. Erneute Docker-Prüfung fehlgeschlagen: {error}"
                )
            }
        })?;
        let detail = if images.is_empty() {
            compose::summary(&current)
        } else {
            match images.len() {
                1 => "1 Dienst aktualisiert und gestartet.".to_owned(),
                n => format!("{n} Dienste aktualisiert und gestartet."),
            }
        };
        self.report.state.compose = Some(current);
        Ok(detail)
    }
}

fn append(result: Result<String>, next: Result<String>, step: &str) -> Result<String> {
    let failed = result.is_err() || next.is_err();
    let message = |r: Result<String>| r.unwrap_or_else(|error| error.to_string());
    let summary = format!("{} {step}: {}", message(result), message(next));
    if failed {
        bail!(summary);
    }
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn post_update_errors_cannot_hide_or_overwrite_each_other() {
        let result = append(
            Err(anyhow::anyhow!("Update fehlgeschlagen.")),
            Err(anyhow::anyhow!("dpkg belegt.")),
            "Autoremove",
        );
        let result = append(result, Ok("Cache bereinigt.".into()), "Autoclean");
        assert_eq!(
            result.unwrap_err().to_string(),
            "Update fehlgeschlagen. Autoremove: dpkg belegt. Autoclean: Cache bereinigt."
        );
        assert!(
            append(
                Ok("Update ok.".into()),
                Err(anyhow::anyhow!("Fehler.")),
                "Autoclean"
            )
            .is_err()
        );
    }
}
