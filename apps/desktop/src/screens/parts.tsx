/** The pieces every page is made of. */

import type { ReactNode } from "react";
import { Icon, type IconName } from "../components/Icon";
import type { Capability } from "../lib/ipc";
import { screenInfo, type Screen } from "./meta";
import type { ScreenCtx } from "./Screens";

export function Page({ id, actions, children }: { id: Screen; actions?: ReactNode; children: ReactNode }) {
  const s = screenInfo(id);
  return (
    <section className="page" aria-label={s.title} data-screen={id}>
      <header className="page-head">
        <span className="page-icon"><Icon name={s.icon} size={22} /></span>
        <div>
          <h2>{s.title}</h2>
          <p>{s.sub}</p>
        </div>
        <div className="page-actions">{actions}</div>
      </header>
      <div className="page-body">{children}</div>
    </section>
  );
}

export function Card({ title, icon, meta, wide, children, className }: { title: string; icon?: IconName; meta?: ReactNode; wide?: boolean; children: ReactNode; className?: string }) {
  return (
    <article className={`card ${wide ? "wide" : ""} ${className ?? ""}`}>
      <header>{icon && <Icon name={icon} size={17} />}<h3>{title}</h3>{meta && <span className="card-meta">{meta}</span>}</header>
      {children}
    </article>
  );
}

export function Tag({ kind, children }: { kind: "live" | "partial" | "planned" | "off"; children: ReactNode }) {
  return <span className={`tag tag-${kind}`}>{children}</span>;
}

export function Stat({ label, value, note }: { label: string; value: ReactNode; note?: string }) {
  return <div className="stat"><small>{label}</small><b>{value}</b>{note && <em>{note}</em>}</div>;
}

export function Toggle({ on, disabled, onChange, label }: { on: boolean; disabled?: boolean; onChange: (v: boolean) => void; label: string }) {
  return (
    <button className={`pill ${on ? "on" : ""}`} role="switch" aria-checked={on} aria-label={label} disabled={disabled}
      onClick={() => onChange(!on)}>{on ? "On" : "Off"}</button>
  );
}

export function usePerm(ctx: ScreenCtx) {
  const granted = (c: Capability) => !!ctx.perms && !ctx.perms.stopped && ctx.perms.items.some((i) => i.capability === c && i.granted);
  const set = (c: Capability, on: boolean) => ctx.setCapability(c, on);
  return { granted, set };
}
