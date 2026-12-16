use super::*;
use chrono::{Datelike, Days, Local, NaiveTime, TimeZone};

#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Calendar {
    Daily { time: String },
    Weekdays { time: String },
    Weekly { time: String, days: Vec<u32> },
    Monthly { time: String, day: u32 },
}

impl Calendar {
    pub fn next(&self, after: u64) -> Result<u64> {
        let time = match self {
            Self::Daily { time } | Self::Weekdays { time } => time,
            Self::Weekly { time, days } => {
                ensure!(
                    !days.is_empty() && days.len() <= 7 && days.iter().all(|d| (1..=7).contains(d)),
                    "请选择有效的每周执行日"
                );
                time
            }
            Self::Monthly { time, day } => {
                ensure!(*day <= 31, "请选择每月执行日期");
                time
            }
        };
        let clock = NaiveTime::parse_from_str(time, "%H:%M").context("请选择执行时间")?;
        ensure!(
            clock.format("%H:%M").to_string() == *time,
            "时间格式应为 HH:MM"
        );
        let start = Local
            .timestamp_opt(after.try_into()?, 0)
            .single()
            .context("时间超出范围")?
            .date_naive();
        // A 31st may skip a short month. A missing DST time skips that date.
        for offset in 0..=124 {
            let date = start
                .checked_add_days(Days::new(offset))
                .context("日期超出范围")?;
            let weekday = date.weekday().number_from_monday();
            let matches = match self {
                Self::Daily { .. } => true,
                Self::Weekdays { .. } => weekday <= 5,
                Self::Weekly { days, .. } => days.contains(&weekday),
                Self::Monthly { day: 0, .. } => date.succ_opt().is_some_and(|d| d.day() == 1),
                Self::Monthly { day, .. } => date.day() == *day,
            };
            if matches
                && let Some(at) = Local.from_local_datetime(&date.and_time(clock)).earliest()
                && at.timestamp() > after as i64
            {
                return Ok(at.timestamp() as u64);
            }
        }
        bail!("无法计算下次执行时间")
    }
}

impl Work {
    /// Returns true when enabling should only arm the timer, without starting a job.
    pub fn arm_calendar(&mut self, op: &str, at: u64) -> Result<bool> {
        let Some(calendar) = &self.flow.schedule else {
            return Ok(false);
        };
        if op == "enable" {
            self.next = calendar.next(at)?;
            self.enabled = true;
            self.waiting_for_slot = true;
            return Ok(true);
        }
        if op == "tick" && self.next <= at {
            self.next = calendar.next(at)?;
            self.waiting_for_slot = false;
        }
        Ok(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ts(month: u32, day: u32, hour: u32) -> u64 {
        Local
            .with_ymd_and_hms(2024, month, day, hour, 0, 0)
            .earliest()
            .unwrap()
            .timestamp() as u64
    }
    #[test]
    fn next_calendar_slot() {
        let time = "09:00".to_owned();
        assert_eq!(
            Calendar::Daily { time: time.clone() }
                .next(ts(1, 1, 9))
                .unwrap(),
            ts(1, 2, 9)
        );
        assert_eq!(
            Calendar::Weekdays { time: time.clone() }
                .next(ts(1, 5, 10))
                .unwrap(),
            ts(1, 8, 9)
        );
        let weekly = Calendar::Weekly {
            time: time.clone(),
            days: vec![1, 7],
        };
        assert_eq!(weekly.next(ts(1, 5, 10)).unwrap(), ts(1, 7, 9));
        assert_eq!(weekly.next(ts(1, 7, 9)).unwrap(), ts(1, 8, 9));
        assert_eq!(
            Calendar::Monthly {
                time: time.clone(),
                day: 31
            }
            .next(ts(1, 31, 9))
            .unwrap(),
            ts(3, 31, 9)
        );
        assert_eq!(
            Calendar::Monthly { time, day: 0 }
                .next(ts(2, 1, 9))
                .unwrap(),
            ts(2, 29, 9)
        );
    }
    #[test]
    fn calendar_enable_waits_even_with_backlog() {
        let mut w = Work::default();
        w.flow.minutes = 0;
        w.flow.schedule = Some(Calendar::Daily {
            time: "09:00".into(),
        });
        w.watch.queue.push_back(watch::Event {
            id: "1".into(),
            status: "new".into(),
            reason: "test".into(),
        });
        assert!(w.arm_calendar("enable", ts(1, 1, 8)).unwrap());
        let mut w: Work = serde_json::from_value(json!(w)).unwrap();
        assert!(!w.due(ts(1, 1, 8)));
        assert!(w.due(ts(1, 1, 9)));
        assert!(!w.arm_calendar("tick", ts(1, 1, 9)).unwrap());
        assert!(w.due(ts(1, 1, 10)));
        w.watch.queue.clear();
        assert_eq!(w.next, ts(1, 2, 9));
        assert!(!w.due(ts(1, 1, 10)));
    }
    #[test]
    fn invalid_calendar() {
        for v in [
            json!({"kind":"weekly","days":[],"time":"09:00"}),
            json!({"kind":"monthly","day":32,"time":"09:00"}),
            json!({"kind":"daily","time":"24:00"}),
        ] {
            assert!(
                serde_json::from_value::<Calendar>(v)
                    .unwrap()
                    .next(now())
                    .is_err()
            );
        }
    }
}
