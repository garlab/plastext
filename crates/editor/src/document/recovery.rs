//! Recovery copies belong to the failed save destination, including Save As.
//! Keep them separate from transient notices and the live document checkpoint.
use super::*;
use std::path::Path;

pub(super) struct RecoveryCopy {
    pub path: PathBuf,
    pub target: PathBuf,
}

impl EditingDocument {
    pub(super) fn report_save_failure(
        &mut self,
        target: PathBuf,
        error: plastext_buffer::SaveFailure,
    ) {
        let warning = if error.target_may_have_changed {
            " The file on disk may have changed. Check it before saving again."
        } else {
            ""
        };
        let name = target
            .file_name()
            .unwrap_or(target.as_os_str())
            .to_string_lossy();
        self.notice = Some(format!("Couldn't save {name}. {}{warning}", error.message).into());
        if let Some(path) = error.recovery_path {
            self.recovery = Some(RecoveryCopy { path, target });
        }
    }

    /// The retained backup and the path the failed save tried to write.
    pub fn recovery_copy(&self) -> Option<(&Path, &Path)> {
        self.recovery
            .as_ref()
            .map(|copy| (copy.path.as_path(), copy.target.as_path()))
    }

    pub fn dismiss_recovery(&mut self, path: &Path, cx: &mut Context<Self>) {
        if self.recovery.take_if(|copy| copy.path == path).is_some() {
            cx.notify();
        }
    }

    pub fn export_recovery(&mut self, path: &Path, cx: &mut Context<Self>) {
        if self.is_saving() || self.file_operation {
            return;
        }
        let Some(copy) = self.recovery.as_ref().filter(|copy| copy.path == path) else {
            return;
        };
        let name = copy
            .target
            .file_name()
            .unwrap_or_default()
            .to_string_lossy();
        let selection = cx.prompt_for_new_path(
            copy.target.parent().unwrap_or(Path::new(".")),
            Some(&format!("Recovered-{name}")),
        );
        let source = copy.path.clone();
        let cancel = self.cancel.clone();
        self.save_preparing = true;
        cx.spawn(async move |this, cx| {
            let notice = match selection.await {
                Ok(Ok(Some(destination))) => {
                    let work = cx.background_executor().spawn(async move {
                        match plastext_buffer::export_recovery_copy(&source, &destination, &cancel) {
                            Ok(()) => format!("Saved the recovery copy to {}.", destination.display()),
                            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                                "The destination already exists. Choose a new name for the recovery copy.".into()
                            }
                            Err(error) => format!("Couldn't export the recovery copy. {error}"),
                        }
                    });
                    Some(work.await)
                }
                Ok(Err(error)) => Some(format!("Couldn't choose a recovery location. {error}")),
                Ok(Ok(None)) | Err(_) => None,
            };
            this.update(cx, |this, cx| {
                this.save_preparing = false;
                if let Some(notice) = notice {
                    this.notice = Some(notice.into());
                }
                cx.notify();
            }).ok();
        }).detach();
        cx.notify();
    }
}
