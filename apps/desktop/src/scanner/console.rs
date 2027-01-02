//! Sending what the user types on the Console.

use gpui_kit::Context;
use obdii::ObdError;

use super::Scanner;
use crate::console::{self, Console, Verdict};

impl Scanner {
    pub fn console(&self) -> &Console {
        &self.console
    }

    /// Sends a command that the user typed. One that changes something in the car, or may, is only sent
    /// once the user has confirmed it: see [`Console::asking`]. `None` if nothing can be sent now.
    pub fn send_command(&mut self, text: &str, cx: &mut Context<Self>) -> Option<Verdict> {
        let command = console::tidy(text);
        if self.car().is_none() || self.console.is_sending() || command.is_empty() {
            return None;
        }
        let verdict = self.console.consider(&command);
        if verdict == Verdict::Send {
            self.send_now(command, cx);
        }
        cx.notify();
        Some(verdict)
    }

    /// The user confirmed the command that they were asked about. Without that question, on the same
    /// connection, nothing is sent.
    pub fn confirm_command(&mut self, cx: &mut Context<Self>) {
        if let Some(question) = self.console.asking.take() {
            self.send_now(question.command, cx);
        }
        cx.notify();
    }

    pub fn cancel_command(&mut self, cx: &mut Context<Self>) {
        self.console.asking = None;
        cx.notify();
    }

    fn send_now(&mut self, command: String, cx: &mut Context<Self>) {
        self.console.asking = None;
        let Some(car) = self.car() else { return };
        let (client, typed) = (car.client.clone(), command.clone());
        let task = cx.spawn(async move |this, cx| {
            let result = client.send_raw(&typed).await;
            let _ = this.update(cx, |this, cx| {
                if let Err(ObdError::ConnectionLost { .. }) = result {
                    return this.connection_lost(cx);
                }
                let clear = this
                    .console
                    .answered(&result, &client.ecus_with_fault_codes());
                if let Some(clear) = clear {
                    this.codes_cleared_by_command(clear);
                }
                cx.notify();
            });
        });
        self.console.sending(command, task);
    }

    /// Nothing that was read before it may pass for what the car says now.
    pub(super) fn codes_cleared_by_command(&mut self, clear: console::CommandClear) {
        self.testing = None;
        self.codes.cleared_by_command(clear);
    }
}
