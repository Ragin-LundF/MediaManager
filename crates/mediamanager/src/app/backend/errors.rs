//! Words for what went wrong: what happened, then what to do.

use mm_app::Error;
use mm_domain::jobs::ErrorCode;

use crate::app::i18n::{t, tr};

pub fn error_text(error: &Error) -> String {
    match error {
        Error::NoRoots => t("error.no_folder").to_owned(),
        Error::RootUnreachable { path, code } => format!("{}: {}", path.display(), code_text(*code)),
        Error::RootOverlaps { path, library } => {
            tr("error.folder_overlaps", &[("path", &path.display()), ("name", library)])
        }
        Error::NotFound => t("error.gone").to_owned(),
        Error::NewerDatabase => t("error.newer_database").to_owned(),
        Error::DataFolder(_) => t("error.data_folder").to_owned(),
        Error::Keychain => t("error.keychain").to_owned(),
        Error::Database(_) => t("error.database").to_owned(),
        Error::Internal => t("error.internal").to_owned(),
    }
}

pub fn code_text(code: ErrorCode) -> &'static str {
    match code {
        ErrorCode::NotFound => t("error.not_found"),
        ErrorCode::PermissionDenied => t("error.permission"),
        ErrorCode::DiskFull => t("error.disk_full"),
        ErrorCode::TargetExists => t("error.target_exists"),
        ErrorCode::InvalidPath => t("error.invalid_path"),
        ErrorCode::InvalidData => t("error.invalid_data"),
        ErrorCode::ToolMissing => t("error.tool_missing"),
        ErrorCode::Network => t("error.network"),
        ErrorCode::RateLimited => t("error.rate_limited"),
        ErrorCode::Unauthorized => t("error.unauthorized"),
        ErrorCode::NoMatch => t("error.no_match"),
        ErrorCode::Internal => t("error.internal"),
    }
}
