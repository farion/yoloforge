use super::OpenCodeClient;
use anyhow::{ensure,Result};
use factory_core::statistics_native::NativeStatisticEvent;
use serde_json::Value;

pub struct NativeStatisticsPage {
    pub events:Vec<NativeStatisticEvent>,
    pub after:u64,
    pub more:bool,
    pub observed_unix_ms:u64,
    pub active_unix_ms:u64,
}
impl NativeStatisticsPage {
    fn new(events:Vec<NativeStatisticEvent>,after:u64,more:bool,sampled:u64,active:bool)->Self {
        let last=events.iter().map(|event|event.at_ms).max().unwrap_or(0);
        Self {events,after,more,observed_unix_ms:if more {last}else {sampled.max(last)},
            active_unix_ms:if !more&&active {sampled}else {0}}
    }
}
impl OpenCodeClient {
    /// A bounded durable log page, never the volatile /api/event feed.
    /// Cursor advances across irrelevant events as well as statistic facts.
    pub async fn statistics_page(&self,session:&str,after:u64)->Result<NativeStatisticsPage> {
        ensure!(session.starts_with("ses_") && session.len()>4 && session.len()<=200
            && session.bytes().all(|c|c.is_ascii_alphanumeric()||matches!(c,b'_'|b'-')),"Invalid native statistics session");
        if let Some(page)=self.request(reqwest::Method::GET,
            &format!("/factory-statistics?session={session}&after={after}"),None).await? {
            let cursor=page["after"].as_u64().ok_or_else(||anyhow::anyhow!("Native statistics cursor missing"))?;
            ensure!(cursor>=after,"Native statistics cursor moved backwards");
            let more=page["more"].as_bool().ok_or_else(||anyhow::anyhow!("Native statistics page boundary missing"))?;
            ensure!(!more||cursor>after,"Native statistics source did not advance its exclusive cursor");
            let values=page["events"].as_array().ok_or_else(||anyhow::anyhow!("Native statistics events missing"))?;
            ensure!(values.len()<=64,"Native statistics page exceeds event limit");
            let mut events=Vec::new();
            let mut previous=after;
            for value in values {
                ensure!(value.pointer("/data/sessionID").and_then(Value::as_str)==Some(session),"Foreign native statistics session");
                let event=NativeStatisticEvent::from_log(value).ok_or_else(||anyhow::anyhow!("Invalid native statistics fact"))?;
                ensure!(event.sequence>previous&&event.sequence<=cursor,"Native statistics event cursor mismatch");
                previous=event.sequence;
                events.push(event);
            }
            ensure!(events.iter().map(|event|event.files.len()).sum::<usize>()<=256,"Native statistics page exceeds file limit");
            let sampled=page["sampled_at"].as_u64().unwrap_or(0);
            ensure!(sampled<=i64::MAX as u64,"Invalid native observation clock");
            return Ok(NativeStatisticsPage::new(events,cursor,more,sampled,page["active"].as_bool().unwrap_or(false)));
        }
        // Historical runtimes have no file-capture extension. Their durable
        // lifecycle log may still be available; never invent file baselines.
        let mut response=self.client.get(format!("{}/api/experimental/session/{session}/log",
            self.endpoint().trim_end_matches('/')))
            .basic_auth("opencode",Some(&self.registration.password))
            .query(&[("after",after.to_string()),("follow","false".into())])
            .send().await?;
        if response.status()==reqwest::StatusCode::NOT_FOUND {return Ok(NativeStatisticsPage::new(vec![],after,false,0,false));}
        response=response.error_for_status()?;
        let mut line=Vec::new();
        let mut data=Vec::new();
        let mut events=Vec::new();
        let mut cursor=after;
        let mut count=0;
        let mut files=0usize;
        let mut measured_bytes=0usize;
        while let Some(chunk)=response.chunk().await? {
            for bytes in chunk.split_inclusive(|c|*c==b'\n') {
                ensure!(line.len()+data.len()+bytes.len()<=16*1024*1024,"Native statistic event exceeds limit");
                line.extend_from_slice(bytes);
                if line.last()!=Some(&b'\n') {continue;}
                let content=line[..line.len()-1].strip_suffix(b"\r").unwrap_or(&line[..line.len()-1]);
                if content.is_empty() && !data.is_empty() {
                    let mut event:Value=serde_json::from_slice(&data)?;
                    if let Some(text)=event.as_str() {event=serde_json::from_str(text)?;}
                    if let Some(sequence)=event.pointer("/durable/seq").and_then(Value::as_u64) {
                        ensure!(sequence>cursor,"Native statistic log did not advance its exclusive cursor");
                        ensure!(event.pointer("/data/sessionID").and_then(Value::as_str)==Some(session),
                            "Foreign native statistic event");
                        if let Some(event)=NativeStatisticEvent::from_log(&event) {
                            ensure!(event.files.len()<=256,"Native statistic event exceeds file limit");
                            if !events.is_empty()&&(files+event.files.len()>256||measured_bytes+data.len()>3*1024*1024) {
                                return Ok(NativeStatisticsPage::new(events,cursor,true,0,false));
                            }
                            files+=event.files.len();measured_bytes+=data.len();events.push(event);
                        }
                        cursor=cursor.max(sequence);
                        count+=1;
                        if count>=64 {return Ok(NativeStatisticsPage::new(events,cursor,true,0,false));}
                    }
                    data.clear();
                } else if let Some(value)=content.strip_prefix(b"data:") {
                    if !data.is_empty() {data.push(b'\n');}
                    data.extend_from_slice(value.strip_prefix(b" ").unwrap_or(value));
                }
                line.clear();
            }
        }
        ensure!(line.is_empty()&&data.is_empty(),"Truncated native statistic log");
        Ok(NativeStatisticsPage::new(events,cursor,false,0,false))
    }
}

#[cfg(test)]
#[path = "../tests/unit/statistics/tests.rs"]
mod tests;
