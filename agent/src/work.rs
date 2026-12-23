use anyhow::{Context, Result, bail};
use updater_link::{
    Action, ImageChange, InstallPlan, Maintenance, Mode, Package, Plan, Selection, Stack,
};

use crate::packages::Operation;
use crate::{Worker, compose, inventory, packages};

impl Worker {
    pub(super) async fn perform(
        &mut self,
        action: Action,
        stack: Option<Stack>,
        changes: &mut Vec<Package>,
        images: &mut Vec<ImageChange>,
    ) -> Result<String> {
        match action {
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

    async fn refresh(&mut self) -> Result<Plan> {
        self.step("Paketquellen aktualisieren")?;
        packages::refresh().await?;
        self.step("Updates und Abhängigkeiten prüfen")?;
        self.report.inventory = Some(inventory::read().await);
        Operation::Full.simulate().await
    }

    async fn packages(&mut self, action: Action, changes: &mut Vec<Package>) -> Result<String> {
        let approved = self.report.state.plan.take();
        let install = self.report.state.install.take();
        let current = self.refresh().await?;
        match action {
            Action::Scan => {
                let n = current.packages.updates.len();
                self.report.state.plan = Some(current);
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
                self.install(op, install.plan, changes).await
            }
            Action::Upgrade { .. } => {
                let approved = approved.context("Kein Paketstand freigegeben.")?;
                if approved.packages != current.packages {
                    self.report.state.plan = Some(current);
                    bail!(
                        "Paketstand geändert. Nichts installiert. Neue Liste prüfen und erneut freigeben."
                    );
                }
                self.install(Operation::Full, approved, changes).await
            }
            _ => unreachable!(),
        }
    }

    async fn install(
        &mut self,
        op: Operation,
        plan: Plan,
        changes: &mut Vec<Package>,
    ) -> Result<String> {
        // The pre-install hook reads the exact approval from state.json.
        // Never expose a partial upgrade plan as a manual full upgrade.
        self.report.state.plan = Some(plan);
        self.step("Pakete installieren")?;
        let result = packages::install(&op).await;
        let updates = self
            .report
            .state
            .plan
            .take()
            .context("Paketplan fehlt.")?
            .packages
            .updates;
        result?;
        self.step("Installation kontrollieren")?;
        packages::verify(&updates).await?;
        *changes = updates;
        self.report.inventory = Some(inventory::read().await);
        self.report.state.plan = Some(Operation::Full.simulate().await?);
        Ok(match changes.len() {
            1 => "1 Paket installiert und geprüft.".to_owned(),
            n => format!("{n} Pakete installiert und geprüft."),
        })
    }

    async fn maintain(
        &mut self,
        rule: &Maintenance,
        changes: &mut Vec<Package>,
        images: &mut Vec<ImageChange>,
    ) -> Result<String> {
        let mut details = Vec::new();
        if let Some(scope) = &rule.packages {
            self.report.state.install = None;
            self.report.state.plan = None;
            let full = self.refresh().await?;
            let count = full
                .packages
                .updates
                .iter()
                .filter(|p| p.from.is_some() && scope.package(&p.name))
                .count();
            let selected = if matches!(scope, Selection::All) || count == 0 {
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
            if rule.mode == Mode::Check || count == 0 {
                self.report.state.plan = Some(full);
                details.push(format!("Debian · {count} ausstehend."));
            } else {
                let (op, plan) = if matches!(scope, Selection::All) {
                    (Operation::Full, full)
                } else {
                    selected.context("Keine passenden Updates.")?
                };
                details.push(self.install(op, plan, changes).await?);
            }
        }
        if let Some(scope) = &rule.docker {
            if compose::installed() {
                details.push(self.maintain_docker(scope, rule, images).await?);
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
