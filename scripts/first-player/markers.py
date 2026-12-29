"""Diagnostic names only. Do not log identity, room, requests or credentials."""
from pathlib import Path
p=Path('crates/client/src/play.rs')
s=p.read_text()
s+="""
#[cfg(target_arch="wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen(inline_js = "export function frame_marker(name){ (window.marks??=[]).push([Date.now(),name]); }")]
extern "C" {pub(crate) fn frame_marker(name: &str);}
#[cfg(not(target_arch="wasm32"))]
pub(crate) fn frame_marker(_: &str){}
"""
s=s.replace('crate::party::challenge(self.session.watch_room().clone(), *nonce);','''frame_marker("watch challenge");
                        crate::party::challenge(self.session.watch_room().clone(), *nonce);''')
s=s.replace('''            match &e {
                SessionEvent::WatchChallenge''','''            if self.session.watching(){
                match &e {
                    SessionEvent::Failed(_) => frame_marker("watch session failed"),
                    SessionEvent::Reconnecting=>frame_marker("watch reconnecting"),
                    SessionEvent::Error(ErrorCode::CannotWatch)=>frame_marker("watch room cannot watch"),
                    _=>{}
                }
            }
            match &e {
                SessionEvent::WatchChallenge''')
s=s.replace('''                n.record_completed_replay();''','''                frame_marker("record result");
                n.record_completed_replay();''')
p.write_text(s)
p=Path('crates/client/src/party.rs')
s=p.read_text().replace('''                PartyEvent::Error(PartyErrorCode::CannotWatch) => {''','''                PartyEvent::Error(PartyErrorCode::CannotWatch) => {
                    crate::play::frame_marker("party refused renewal");''').replace('''                        crate::play::answer_watch''','''                        crate::play::frame_marker("party granted");
                        crate::play::answer_watch''')
p.write_text(s)
