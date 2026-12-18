// Copyright 2026 Contextual, Inc. https://mesher.sh
// This notice may not be modified or removed.
// SPDX-License-Identifier: Apache-2.0

//! The syntax of a schedule, as the host's `cron` connector reads it: the
//! classic five fields, `minute hour day-of-month month day-of-week`, each a
//! comma list of `*`, a number, a range `a-b` or a step `*/n`, `a-b/n`,
//! `a/n`. Months and weekdays may be named (`jan`, `mon`) and Sunday is 0 or
//! 7. The macros `@hourly`, `@daily`, `@midnight`, `@weekly`, `@monthly`,
//! `@yearly` and `@annually` stand for their usual expressions.

const MONTHS: [&str; 12] = [
    "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
];
const WEEKDAYS: [&str; 7] = ["sun", "mon", "tue", "wed", "thu", "fri", "sat"];

/// The macros a schedule may be instead of five fields.
const MACROS: [&str; 7] = [
    "@hourly",
    "@daily",
    "@midnight",
    "@weekly",
    "@monthly",
    "@yearly",
    "@annually",
];

/// One field: its name, its range, and the names that stand for numbers
/// from `names_from`.
struct Field {
    label: &'static str,
    min: u32,
    max: u32,
    names: &'static [&'static str],
    names_from: u32,
}

const FIELDS: [Field; 5] = [
    Field {
        label: "minute",
        min: 0,
        max: 59,
        names: &[],
        names_from: 0,
    },
    Field {
        label: "hour",
        min: 0,
        max: 23,
        names: &[],
        names_from: 0,
    },
    Field {
        label: "day of month",
        min: 1,
        max: 31,
        names: &[],
        names_from: 0,
    },
    Field {
        label: "month",
        min: 1,
        max: 12,
        names: &MONTHS,
        names_from: 1,
    },
    Field {
        label: "day of week",
        min: 0,
        max: 7,
        names: &WEEKDAYS,
        names_from: 0,
    },
];

impl Field {
    fn number(&self, text: &str) -> Result<u32, String> {
        let lower = text.to_ascii_lowercase();
        if let Some((n, _)) = (self.names_from..)
            .zip(self.names)
            .find(|(_, name)| **name == lower)
        {
            return Ok(n);
        }
        match text.parse::<u32>() {
            Ok(n) if (self.min..=self.max).contains(&n) => Ok(n),
            _ => Err(format!(
                "{}: {text:?} is not a number from {} to {}",
                self.label, self.min, self.max
            )),
        }
    }

    fn check(&self, text: &str) -> Result<(), String> {
        for item in text.split(',') {
            let (range, step) = match item.split_once('/') {
                Some((range, step)) => match step.parse::<u32>() {
                    Ok(step) if step > 0 => (range, true),
                    _ => return Err(format!("{}: {step:?} is not a step", self.label)),
                },
                None => (item, false),
            };
            if range == "*" {
                continue;
            }
            let (from, to) = if let Some((from, to)) = range.split_once('-') {
                (self.number(from)?, self.number(to)?)
            } else {
                let from = self.number(range)?;
                (from, if step { self.max } else { from })
            };
            if from > to {
                return Err(format!("{}: {range:?} runs backwards", self.label));
            }
        }
        Ok(())
    }
}

/// Checks that `expression` is a schedule the host's `cron` connector
/// reads: five fields or a macro.
///
/// # Errors
///
/// Says what is wrong, naming the field.
pub fn check_cron(expression: &str) -> Result<(), String> {
    let expression = expression.trim();
    if expression.starts_with('@') {
        return if MACROS.contains(&expression) {
            Ok(())
        } else {
            Err(format!("{expression}: not a known macro"))
        };
    }
    let fields: Vec<&str> = expression.split_whitespace().collect();
    if fields.len() != FIELDS.len() {
        return Err("expected five fields: minute hour day-of-month month day-of-week".into());
    }
    for (field, text) in FIELDS.iter().zip(fields) {
        field.check(text)?;
    }
    Ok(())
}

/// Checks that `zone` is an IANA time zone, such as `Europe/Istanbul` or
/// `UTC`, in the time zone database this crate bundles.
///
/// # Errors
///
/// Says that it is not one.
pub fn check_time_zone(zone: &str) -> Result<(), String> {
    jiff::tz::TimeZone::get(zone)
        .map(drop)
        .map_err(|_| format!("{zone:?} is not an IANA time zone, such as UTC or Europe/Istanbul"))
}
