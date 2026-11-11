//! 時刻の表記。

use semantic_agent_schema_domain::Timestamp;

/// UNIX 時刻（秒）を RFC 3339 の UTC（`2023-11-14T22:13:20Z`）にする。暦は 1970-01-01 からの日数で求める。
pub(crate) fn rfc3339(at: Timestamp) -> String {
    let seconds = at.0;
    let days = seconds.div_euclid(86_400);
    let rest = seconds.rem_euclid(86_400);
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted_month + 2) / 5 + 1;
    let month = if shifted_month < 10 {
        shifted_month + 3
    } else {
        shifted_month - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rest / 3_600,
        rest % 3_600 / 60,
        rest % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 秒を_rfc_3339_の_utc_にする() {
        let cases = [
            (0, "1970-01-01T00:00:00Z"),
            (1_700_000_000, "2023-11-14T22:13:20Z"),
            (951_782_400, "2000-02-29T00:00:00Z"),
            (4_102_444_799, "2099-12-31T23:59:59Z"),
        ];
        let wrong: Vec<String> = cases
            .iter()
            .map(|(seconds, _)| rfc3339(Timestamp(*seconds)))
            .zip(cases.iter().map(|(_, expected)| *expected))
            .filter(|(actual, expected)| actual != expected)
            .map(|(actual, expected)| format!("{actual} != {expected}"))
            .collect();
        assert_eq!(wrong, Vec::<String>::new());
    }
}
