//! Queue screen: grouped jobs, live progress, logs, pause/resume, and
//! import/export.

use gpui::{
    AnyElement, Context, FontWeight, IntoElement, Styled, Window, div, prelude::*, px, rgb,
};
use media_forge::video::{Job, JobStatus};

use crate::state::MediaForgeApp;
use crate::views::{empty_state, job_status_color, job_status_label, page_header, scroll_body};
use crate::{theme, widgets};

impl MediaForgeApp {
    pub fn queue_view(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let total = self.queue.jobs.len();
        let header = page_header(
            "Queue",
            format!(
                "{} job{} · {} pending",
                total,
                if total == 1 { "" } else { "s" },
                self.queue.pending_count()
            ),
            div()
                .flex()
                .items_center()
                .gap(theme::dim(8.0))
                .child(
                    widgets::button("load-queue", "Load Queue", widgets::ButtonKind::Ghost, true)
                        .on_click(cx.listener(|app, _, _, cx| app.import_queue(cx))),
                )
                .child(
                    widgets::button(
                        "save-queue",
                        "Save Queue",
                        widgets::ButtonKind::Ghost,
                        !self.queue.jobs.is_empty(),
                    )
                    .on_click(cx.listener(|app, _, _, cx| app.export_queue(cx))),
                )
                .child(
                    widgets::button(
                        "clear-completed",
                        "Clear Completed",
                        widgets::ButtonKind::Ghost,
                        self.queue
                            .jobs
                            .iter()
                            .any(|job| matches!(job.status, JobStatus::Completed)),
                    )
                    .on_click(cx.listener(|app, _, _, cx| app.clear_completed(cx))),
                )
                .child(if self.queue.paused {
                    widgets::button("resume-queue", "Resume", widgets::ButtonKind::Primary, true)
                        .on_click(cx.listener(|app, _, _, cx| app.resume_queue(cx)))
                        .into_any_element()
                } else {
                    widgets::button("pause-queue", "Pause", widgets::ButtonKind::Outline, true)
                        .on_click(cx.listener(|app, _, _, cx| app.pause_queue(cx)))
                        .into_any_element()
                }),
        );

        let body = if self.queue.jobs.is_empty() {
            empty_state(
                "≡",
                "Nothing queued yet",
                "Add a job from the Convert screen. Jobs run one at a time and keep their settings after a restart.",
            )
            .into_any_element()
        } else {
            let summary = self.queue_summary();
            let groups = self.queue_groups(cx);
            div()
                .flex()
                .flex_col()
                .gap(theme::dim(16.0))
                .child(summary)
                .child(groups)
                .into_any_element()
        };

        div()
            .size_full()
            .flex()
            .flex_col()
            .child(header)
            .child(scroll_body(body))
            .into_any_element()
    }

    fn queue_summary(&self) -> AnyElement {
        let total = self.queue.jobs.len();
        let completed = self.queue.completed_count();
        let failed = self
            .queue
            .jobs
            .iter()
            .filter(|job| matches!(job.status, JobStatus::Failed { .. } | JobStatus::Cancelled))
            .count();
        let pending = self.queue.pending_count();
        let eta = self.queue_eta();

        let mut segments = div()
            .flex()
            .gap(theme::dim(4.0))
            .h(theme::dim(7.0))
            .w_full();
        for job in &self.queue.jobs {
            let color = job_status_color(&job.status);
            segments = segments.child(div().flex_1().h_full().rounded_full().bg(color));
        }

        widgets::card()
            .p(theme::dim(16.0))
            .flex()
            .flex_col()
            .gap(theme::dim(12.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(theme::font(12.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(format!("{completed} of {total} jobs complete")),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(theme::dim(12.0))
                            .children(eta.map(|eta| {
                                div()
                                    .font_family(theme::MONO_FONT)
                                    .text_size(theme::font(10.0))
                                    .text_color(theme::muted())
                                    .child(format!("Approx. {eta} remaining"))
                            }))
                            .children(if self.queue.paused {
                                Some(
                                    div()
                                        .text_size(theme::font(10.0))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(rgb(theme::WARNING))
                                        .child("Paused"),
                                )
                            } else {
                                None
                            }),
                    ),
            )
            .child(segments)
            .child(
                div()
                    .flex()
                    .gap(theme::dim(16.0))
                    .text_size(theme::font(9.5))
                    .text_color(theme::faint())
                    .child(format!("{pending} pending"))
                    .child(format!("{failed} failed/cancelled"))
                    .child(format!(
                        "{} queued",
                        self.queue
                            .jobs
                            .iter()
                            .filter(|job| matches!(job.status, JobStatus::Queued))
                            .count()
                    )),
            )
            .into_any_element()
    }

    fn queue_eta(&self) -> Option<String> {
        let running = self.queue.running_job()?;
        let progress = self.queue_progress.get(&running.id)?;
        let speed = progress.speed?;
        if speed <= 0.0 {
            return None;
        }
        let remaining = (running.duration_secs - progress.out_time_secs).max(0.0);
        let queued: f64 = self
            .queue
            .jobs
            .iter()
            .filter(|job| matches!(job.status, JobStatus::Queued))
            .map(|job| job.duration_secs)
            .sum();
        Some(widgets::format_duration((remaining + queued) / speed))
    }

    fn queue_groups(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let mut groups = div().flex().flex_col().gap(theme::dim(16.0));
        let definitions: [(&'static str, &'static str); 4] = [
            ("◷", "Encoding"),
            ("○", "Queued"),
            ("✓", "Completed"),
            ("✕", "Failed"),
        ];
        for (group_index, (glyph, title)) in definitions.into_iter().enumerate() {
            let jobs: Vec<Job> = self
                .queue
                .jobs
                .iter()
                .filter(|job| match group_index {
                    0 => matches!(job.status, JobStatus::Running),
                    1 => matches!(job.status, JobStatus::Queued),
                    2 => matches!(job.status, JobStatus::Completed),
                    _ => matches!(job.status, JobStatus::Failed { .. } | JobStatus::Cancelled),
                })
                .cloned()
                .collect();
            if jobs.is_empty() {
                continue;
            }
            let open = self.queue_groups[group_index];
            let count = jobs.len();
            let mut header = div()
                .id(format!("queue-group-{group_index}"))
                .flex()
                .items_center()
                .gap(theme::dim(8.0))
                .cursor_pointer()
                .py(theme::dim(4.0))
                .child(
                    div()
                        .text_size(theme::font(10.0))
                        .text_color(theme::faint())
                        .child(if open { "▾" } else { "▸" }),
                )
                .child(
                    div()
                        .text_size(theme::font(11.0))
                        .text_color(if group_index == 0 {
                            rgb(theme::WARNING)
                        } else {
                            theme::muted()
                        })
                        .child(glyph),
                )
                .child(
                    div()
                        .text_size(theme::font(9.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme::faint())
                        .child(title.to_uppercase()),
                )
                .child(widgets::neutral_pill(count.to_string()))
                .on_click(
                    cx.listener(move |app, _, _, cx| app.toggle_queue_group(group_index, cx)),
                );
            if group_index == 0 {
                header = header.child(
                    div()
                        .text_size(theme::font(9.0))
                        .text_color(rgb(theme::WARNING))
                        .child("running now"),
                );
            }

            let mut container = div().flex().flex_col().gap(theme::dim(8.0)).child(header);
            if open {
                for job in jobs {
                    container = container.child(self.queue_job_row(&job, cx));
                }
            }
            groups = groups.child(container);
        }
        groups.into_any_element()
    }

    fn queue_job_row(&mut self, job: &Job, cx: &mut Context<Self>) -> AnyElement {
        let id = job.id.clone();
        let name = job.source_name().to_owned();
        let output = job.output.clone();
        let status = job.status.clone();
        let status_color = job_status_color(&status);
        let encoder = job.settings.display_label().to_owned();
        let hdr = job
            .video_info
            .as_ref()
            .is_some_and(|info| info.hdr10.is_some());
        let expanded = self.queue_expanded.contains(&id);
        let progress = self.queue_progress.get(&id).cloned();
        let compact = self.compact();

        let remove = || {
            widgets::icon_button(format!("job-remove-{id}"), "✕", true).on_click(cx.listener({
                let id = id.clone();
                move |app, _, _, cx| app.remove_job(&id, cx)
            }))
        };
        let mut actions = div().flex().items_center().gap(theme::dim(4.0));
        match &status {
            JobStatus::Queued => {
                actions = actions
                    .child(
                        widgets::icon_button(format!("job-up-{id}"), "↑", true).on_click(
                            cx.listener({
                                let id = id.clone();
                                move |app, _, _, cx| app.move_job(&id, "up", cx)
                            }),
                        ),
                    )
                    .child(
                        widgets::icon_button(format!("job-down-{id}"), "↓", true).on_click(
                            cx.listener({
                                let id = id.clone();
                                move |app, _, _, cx| app.move_job(&id, "down", cx)
                            }),
                        ),
                    )
                    .child(remove());
            }
            JobStatus::Running => {
                actions = actions.child(
                    widgets::small_button(
                        format!("job-cancel-{id}"),
                        "Cancel",
                        widgets::ButtonKind::Danger,
                        true,
                    )
                    .on_click(cx.listener({
                        let id = id.clone();
                        move |app, _, _, cx| app.cancel_job(&id, cx)
                    })),
                );
            }
            JobStatus::Completed => {
                actions = actions
                    .child(
                        widgets::icon_button(format!("job-reveal-{id}"), "▣", true).on_click(
                            cx.listener({
                                let output = output.clone();
                                move |app, _, _, cx| app.reveal_output(&output, cx)
                            }),
                        ),
                    )
                    .child(remove());
            }
            JobStatus::Failed { .. } | JobStatus::Cancelled => {
                actions = actions
                    .child(
                        widgets::icon_button(format!("job-retry-{id}"), "↻", true).on_click(
                            cx.listener({
                                let id = id.clone();
                                move |app, _, _, cx| app.retry_job(&id, cx)
                            }),
                        ),
                    )
                    .child(remove());
            }
        }

        let header = div()
            .flex()
            .items_center()
            .gap(theme::dim(8.0))
            .child(
                div()
                    .id(format!("job-expand-{id}"))
                    .size(theme::dim(20.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .text_size(theme::font(9.0))
                    .text_color(theme::faint())
                    .child(if expanded { "▾" } else { "▸" })
                    .on_click(cx.listener({
                        let id = id.clone();
                        move |app, _, _, cx| app.toggle_queue_expanded(&id, cx)
                    })),
            )
            .child(
                div()
                    .text_size(theme::font(11.0))
                    .text_color(status_color)
                    .child(status_glyph(&status)),
            )
            .child(
                div()
                    .text_size(theme::font(12.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(if matches!(status, JobStatus::Completed) {
                        theme::muted()
                    } else {
                        theme::text()
                    })
                    .max_w(theme::dim(300.0))
                    .truncate()
                    .child(name),
            )
            .child(widgets::neutral_pill(encoder))
            .children(
                hdr.then(|| widgets::pill("HDR10", rgb(theme::WARNING), theme::warning_soft())),
            )
            .child(div().flex_1())
            .child(widgets::pill(
                job_status_label(&status).to_uppercase(),
                status_color,
                gpui::rgba(0xffffff0a),
            ))
            .child(actions);

        let mut status_line = div()
            .flex()
            .items_center()
            .gap(theme::dim(8.0))
            .text_size(theme::font(9.5))
            .text_color(theme::faint());
        match &status {
            JobStatus::Queued => {
                status_line = status_line.child("Waiting…");
            }
            JobStatus::Running => {
                let percent = progress
                    .as_ref()
                    .and_then(|progress| progress.percent)
                    .map(|value| value as f32);
                let speed = progress.as_ref().and_then(|progress| progress.speed);
                status_line = status_line
                    .child(div().flex_1().child(widgets::progress_bar(percent)))
                    .child(
                        div()
                            .font_family(theme::MONO_FONT)
                            .child(match (percent, speed) {
                                (Some(percent), Some(speed)) => {
                                    format!("{percent:.0}% · {speed:.1}x")
                                }
                                (Some(percent), None) => format!("{percent:.0}%"),
                                _ => "starting…".to_owned(),
                            }),
                    );
            }
            JobStatus::Completed => {
                let size = job
                    .output_size_bytes
                    .map_or_else(|| "—".to_owned(), widgets::format_size);
                status_line = status_line
                    .child(format!(
                        "{} · {} elapsed",
                        size,
                        widgets::format_elapsed(job.started_at_unix_ms, job.finished_at_unix_ms)
                    ))
                    .child(
                        div()
                            .font_family(theme::MONO_FONT)
                            .child(widgets::format_timestamp(
                                job.finished_at_unix_ms.unwrap_or(0),
                            )),
                    );
            }
            JobStatus::Failed { message } => {
                status_line = status_line.child(
                    div()
                        .text_color(rgb(theme::ERROR))
                        .truncate()
                        .child(message.lines().next().unwrap_or(message).to_owned()),
                );
            }
            JobStatus::Cancelled => {
                status_line = status_line.child("Cancelled");
            }
        }

        let mut row = widgets::card()
            .px(theme::dim(16.0))
            .py(if compact { px(6.0) } else { px(10.0) })
            .flex()
            .flex_col()
            .gap(theme::dim(8.0))
            .child(header)
            .child(
                div()
                    .font_family(theme::MONO_FONT)
                    .text_size(theme::font(9.0))
                    .text_color(theme::faint())
                    .truncate()
                    .child(output),
            )
            .child(status_line);

        if expanded {
            let show_nal = !self.hide_nal;
            let lines: Vec<String> = self
                .queue_logs
                .get(&id)
                .map(|log| {
                    let filtered: Vec<String> = log
                        .iter()
                        .filter(|line| show_nal || !line.to_lowercase().contains("nal"))
                        .cloned()
                        .collect();
                    let start = filtered.len().saturating_sub(80);
                    filtered.into_iter().skip(start).collect()
                })
                .unwrap_or_default();
            let mut log_panel = div()
                .flex()
                .flex_col()
                .gap(theme::dim(8.0))
                .pt(theme::dim(8.0))
                .border_t_1()
                .border_color(theme::hairline())
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(widgets::field_label("Encode log"))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(theme::dim(8.0))
                                .child(
                                    div()
                                        .id(format!("toggle-nal-{id}"))
                                        .cursor_pointer()
                                        .text_size(theme::font(9.0))
                                        .text_color(theme::muted())
                                        .child(if self.hide_nal {
                                            "Show NAL lines"
                                        } else {
                                            "Hide NAL lines"
                                        })
                                        .on_click(cx.listener(|app, _, _, cx| {
                                            app.toggle_hide_nal(cx);
                                        })),
                                )
                                .child(
                                    widgets::small_button(
                                        format!("copy-log-{id}"),
                                        "Copy",
                                        widgets::ButtonKind::Ghost,
                                        !lines.is_empty(),
                                    )
                                    .on_click(cx.listener({
                                        let id = id.clone();
                                        move |app, _, _, cx| {
                                            let text = app
                                                .queue_logs
                                                .get(&id)
                                                .map(|log| log.join("\n"))
                                                .unwrap_or_default();
                                            app.copy_text(text, cx);
                                        }
                                    })),
                                ),
                        ),
                );
            if lines.is_empty() {
                log_panel = log_panel.child(widgets::muted_text("No log output yet."));
            } else {
                log_panel = log_panel.child(
                    div()
                        .id(format!("log-scroll-{id}"))
                        .max_h(theme::dim(200.0))
                        .overflow_y_scroll()
                        .p(theme::dim(8.0))
                        .rounded_md()
                        .bg(gpui::rgba(0x0b0c0eff))
                        .flex()
                        .flex_col()
                        .gap(px(1.0))
                        .font_family(theme::MONO_FONT)
                        .text_size(theme::font(9.5))
                        .text_color(theme::muted())
                        .children(lines.into_iter().map(|line| {
                            let lower = line.to_lowercase();
                            div()
                                .text_color(if lower.contains("error") {
                                    rgb(theme::ERROR)
                                } else if lower.contains("warning") {
                                    rgb(theme::WARNING)
                                } else {
                                    theme::muted()
                                })
                                .child(line)
                        })),
                );
            }
            row = row.child(log_panel);
        }

        row.into_any_element()
    }
}

fn status_glyph(status: &JobStatus) -> &'static str {
    match status {
        JobStatus::Queued => "○",
        JobStatus::Running => "◷",
        JobStatus::Completed => "✓",
        JobStatus::Failed { .. } => "✕",
        JobStatus::Cancelled => "⊘",
    }
}
