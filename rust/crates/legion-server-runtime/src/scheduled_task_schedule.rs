//! Timezone-aware scheduled-task occurrence calculation.

use jiff::{SignedDuration, Timestamp, ToSpan, tz::TimeZone};
use serde_json::Value;

pub(crate) fn zone_name() -> String {
    TimeZone::system().iana_name().unwrap_or("UTC").to_owned()
}

pub(crate) fn next(
    schedule: &Value,
    after: Timestamp,
    zone: &TimeZone,
) -> Result<Option<String>, String> {
    let kind = schedule["type"].as_str().ok_or("Schedule missing type")?;
    let result = match kind {
        "webhook" => return Ok(None),
        "once" => {
            let at = schedule["runAt"]
                .as_str()
                .ok_or("Missing runAt")?
                .parse::<Timestamp>()
                .map_err(|e| e.to_string())?;
            if at <= after {
                return Ok(None);
            }
            at
        }
        "interval" => {
            let millis = schedule["everyMs"]
                .as_i64()
                .or_else(|| {
                    schedule["everyMinutes"]
                        .as_i64()
                        .or_else(|| schedule["intervalMinutes"].as_i64())
                        .and_then(|n| n.checked_mul(60_000))
                })
                .ok_or("Missing positive interval")?;
            if millis <= 0 {
                return Err("Interval must be positive".into());
            }
            after
                .checked_add(SignedDuration::from_millis(millis.max(60_000)))
                .map_err(|e| e.to_string())?
        }
        "fixed_time" => match next_fixed(schedule, after, zone)? {
            Some(at) => at,
            None => return Ok(None),
        },
        "cron" => next_cron(schedule, after, zone)?,
        _ => return Err(format!("Unsupported schedule type {kind}")),
    };
    Ok(Some(result.strftime("%Y-%m-%dT%H:%M:%S%.3fZ").to_string()))
}

fn next_fixed(
    schedule: &Value,
    after: Timestamp,
    zone: &TimeZone,
) -> Result<Option<Timestamp>, String> {
    let time = schedule["timeOfDay"].as_str().ok_or("Missing timeOfDay")?;
    let (hour, minute) = time.split_once(':').ok_or("Expected HH:MM")?;
    let hour = hour.parse::<i8>().map_err(|e| e.to_string())?;
    let minute = minute.parse::<i8>().map_err(|e| e.to_string())?;
    if !(0..24).contains(&hour) || !(0..60).contains(&minute) {
        return Err("Time must be HH:MM".into());
    }
    if schedule["weekdays"].as_array().is_some_and(|days| {
        days.iter()
            .any(|day| !day.as_i64().is_some_and(|n| (0..=6).contains(&n)))
    }) {
        return Err("Weekdays must be integers from zero through six".into());
    }
    let date = after.to_zoned(zone.clone()).date();
    let mut found = None;
    for offset in 0..=7 {
        let day = date.checked_add(offset.days()).map_err(|e| e.to_string())?;
        let weekday = i64::from(day.weekday().to_sunday_zero_offset());
        if let Some(days) = schedule["weekdays"].as_array()
            && !days.is_empty()
            && !days.iter().any(|v| v.as_i64() == Some(weekday))
        {
            continue;
        }
        let at = zone
            .to_zoned(day.at(hour, minute, 0, 0))
            .map_err(|e| e.to_string())?
            .timestamp();
        if at > after {
            found = Some(at);
            break;
        }
    }
    Ok(found)
}

fn next_cron(schedule: &Value, after: Timestamp, zone: &TimeZone) -> Result<Timestamp, String> {
    let expression = schedule["expression"]
        .as_str()
        .ok_or("Missing cron expression")?;
    let parts: Vec<&str> = expression.split_whitespace().collect();
    if parts.len() != 5 {
        return Err("Expected five cron fields".into());
    }
    let limits = [(0, 59), (0, 23), (1, 31), (1, 12), (0, 7)];
    let fields = parts
        .iter()
        .zip(limits)
        .map(|(part, (min, max))| cron_field(part, min, max))
        .collect::<Result<Vec<_>, _>>()?;
    let mut at = Timestamp::from_millisecond((after.as_millisecond() / 60_000 + 1) * 60_000)
        .map_err(|e| e.to_string())?;
    let mut found = None;
    for _ in 0..(366 * 5 * 24 * 60) {
        let local = at.to_zoned(zone.clone());
        let dow = i64::from(local.weekday().to_sunday_zero_offset());
        let dom = fields[2].contains(&i64::from(local.day()));
        let dow_match = fields[4].contains(&dow) || dow == 0 && fields[4].contains(&7);
        let day_match = match (parts[2] == "*", parts[4] == "*") {
            (false, false) => dom || dow_match,
            _ => dom && dow_match,
        };
        if fields[0].contains(&i64::from(local.minute()))
            && fields[1].contains(&i64::from(local.hour()))
            && fields[3].contains(&i64::from(local.month()))
            && day_match
        {
            found = Some(at);
            break;
        }
        at = at
            .checked_add(SignedDuration::from_secs(60))
            .map_err(|e| e.to_string())?;
    }
    found.ok_or_else(|| String::from("Cron has no occurrence in the next five years"))
}

fn cron_field(raw: &str, minimum: i64, maximum: i64) -> Result<Vec<i64>, String> {
    let mut values = Vec::new();
    for part in raw.split(',') {
        let (range, step) = part.split_once('/').map_or((part, Ok(1)), |(a, b)| {
            (a, b.parse::<i64>().map_err(|e| e.to_string()))
        });
        let step = step?;
        if step <= 0 {
            return Err("Cron step must be positive".into());
        }
        let (start, end) = if range == "*" {
            (minimum, maximum)
        } else if let Some((a, b)) = range.split_once('-') {
            (
                a.parse::<i64>().map_err(|e| e.to_string())?,
                b.parse::<i64>().map_err(|e| e.to_string())?,
            )
        } else {
            let n = range.parse::<i64>().map_err(|e| e.to_string())?;
            (n, if part.contains('/') { maximum } else { n })
        };
        if start < minimum || end > maximum || start > end {
            return Err("Cron field out of range".into());
        }
        values.extend((start..=end).step_by(usize::try_from(step).map_err(|e| e.to_string())?));
    }
    Ok(values)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn elapsed_intervals_and_local_weekdays_cross_dst() {
        let zone = TimeZone::get("America/New_York").expect("zone");
        let from = "2026-03-08T06:30:00Z".parse().expect("timestamp");
        assert_eq!(
            next(&json!({"type":"interval","everyMs":3_600_000}), from, &zone)
                .expect("next")
                .as_deref(),
            Some("2026-03-08T07:30:00.000Z")
        );
        assert_eq!(
            next(
                &json!({"type":"fixed_time","timeOfDay":"09:00","weekdays":[1]}),
                from,
                &zone
            )
            .expect("next")
            .as_deref(),
            Some("2026-03-09T13:00:00.000Z")
        );
        let fold = "2026-11-01T05:31:00Z".parse().expect("timestamp");
        assert_eq!(
            next(
                &json!({"type":"fixed_time","timeOfDay":"01:30"}),
                fold,
                &zone
            )
            .expect("next")
            .as_deref(),
            Some("2026-11-02T06:30:00.000Z")
        );
    }

    #[test]
    fn cron_once_and_invalid_schedules_have_explicit_outcomes() {
        let from = "2026-12-11T14:31:12Z".parse().expect("timestamp");
        assert_eq!(
            next(
                &json!({"type":"cron","expression":"5/10 14 * * *"}),
                from,
                &TimeZone::UTC
            )
            .expect("stepped cron")
            .as_deref(),
            Some("2026-12-11T14:35:00.000Z")
        );
        assert!(
            next(
                &json!({"type":"fixed_time","timeOfDay":"09:00","weekdays":[8]}),
                from,
                &TimeZone::UTC
            )
            .is_err()
        );
        assert_eq!(
            next(
                &json!({"type":"cron","expression":"*/15 14 * * 5"}),
                from,
                &TimeZone::UTC
            )
            .expect("cron")
            .as_deref(),
            Some("2026-12-11T14:45:00.000Z")
        );
        assert_eq!(
            next(
                &json!({"type":"once","runAt":"2026-12-11T14:00:00Z"}),
                from,
                &TimeZone::UTC
            )
            .expect("once"),
            None
        );
        assert!(
            next(
                &json!({"type":"cron","expression":"*/0 * * * *"}),
                from,
                &TimeZone::UTC
            )
            .is_err()
        );
        assert!(
            next(
                &json!({"type":"fixed_time","timeOfDay":"25:30"}),
                from,
                &TimeZone::UTC
            )
            .is_err()
        );
    }
}
