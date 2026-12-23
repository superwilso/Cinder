//! Send local plays on the shell's Wi-Fi worker. Each service owns its own cursor in
//! net.rs. One failing service must not stop the other from catching up.
use crate::net;
use cinder_ui::i18n::text;
use std::path::Path;

/// Both apps use the same log, credential files, device clock correction and progress marks.
/// The shell checks connectivity and the user's Send plays preference before calling this.
pub fn submit(log: &str, offset_s: i64) -> (i32, String) {
    let lb = Path::new(&net::lb_token_path())
        .exists()
        .then(|| net::lb_submit(log, offset_s, cinder_ui::cinder_version!()));
    let lf = Path::new(&net::lf_creds_path())
        .exists()
        .then(|| net::lf_submit(log, offset_s));
    report(lb, lf)
}

/// The same listen can go to both services. Report the larger count, or the first error.
/// A silent poll with no new plays leaves the previous status on screen.
fn report(lb: Option<Result<usize, String>>, lf: Option<Result<usize, String>>) -> (i32, String) {
    if lb.is_none() && lf.is_none() {
        return (-1, text("No ListenBrainz token or Last.fm session").into());
    }
    let result = [lb, lf]
        .into_iter()
        .flatten()
        .try_fold(0, |most, r| r.map(|n| most.max(n)));
    match result {
        Ok(0) => (0, String::new()),
        Ok(1) => (1, text("Sent 1 song").into()),
        Ok(n) => (
            n.min(i32::MAX as usize) as i32,
            cinder_ui::ui_format!("Sent {} songs", n),
        ),
        Err(e) => (-1, e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accounts_are_independent_and_plays_count_once() {
        assert_eq!(
            report(None, None),
            (-1, "No ListenBrainz token or Last.fm session".into())
        );
        assert_eq!(report(Some(Ok(0)), None), (0, String::new()));
        assert_eq!(report(None, Some(Ok(1))), (1, "Sent 1 song".into()));
        assert_eq!(report(Some(Ok(2)), Some(Ok(5))), (5, "Sent 5 songs".into()));
        assert_eq!(
            report(Some(Ok(3)), Some(Err("busy".into()))),
            (-1, "busy".into())
        );
        assert_eq!(
            report(Some(Err("token".into())), Some(Err("session".into()))),
            (-1, "token".into())
        );
    }
}
