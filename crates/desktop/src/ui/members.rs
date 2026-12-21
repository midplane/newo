//! The household's members, and adding one.

use super::*;

impl State {
    pub(super) fn open_members(&mut self, tx: &mut Tx) {
        self.form = Form::default();
        self.mode = Mode::Members;
        tx.blur();
    }

    pub(super) fn open_new_member(&mut self, tx: &mut Tx) {
        self.form = Form::default();
        self.mode = Mode::NewMember;
        tx.focus("form/name", false);
    }
}

pub(super) fn view(s: &State, k: &Kit) -> El {
    let mut list = col().key("members").w_full().px(16.0).pb(16.0).child(group_heading(k, "members-title".into(), "Household members"));
    for m in &s.members {
        let accounts = s.accounts.list.iter().filter(|h| h.account.owner.id == m.id && h.account.is_open()).count();
        list = list.child(
            plain_row()
                .key(format!("member-{}", m.id))
                .child(text(m.name.clone()).font(k.ty.ui).color(k.c.text_base).grow(1.0))
                .child(text(count(accounts, "account")).font(k.ty.small).color(k.c.text_faint)),
        );
    }
    if s.members.is_empty() && s.mode == Mode::Members {
        list = list.child(text("No members yet. Press n to add one.").font(k.ty.ui).color(k.c.text_muted).px(8.0).pt(8.0));
    }
    if s.mode == Mode::NewMember {
        let f = &s.form;
        list = list.child(
            form_card(k)
                .child(input(k, f, &f.name, "Name", "A person, or an HUF", "name", |s| &mut s.form.name))
                .child(form_footer(f, k, "Add member")),
        );
    }
    list.scroll(ScrollSpec::default())
}
