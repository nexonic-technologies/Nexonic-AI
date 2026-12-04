import type { IconName } from "../components/Icon";
import { ai } from "../lib/assistant";

export type Screen =
  | "presence" | "nexo" | "group" | "hub" | "memory" | "collective" | "evolution" | "activity"
  | "computer" | "awareness" | "voice" | "personality" | "intelligence" | "privacy" | "ambient" | "world"
  | "settings" | "onboarding" | "licensing";

export type Mode = "world" | "collaborate" | "analyze" | "create" | "automate";

/** The 19 screens of the design coverage matrix, in order. */
export const SCREENS: { id: Screen; n: string; title: string; sub: string; icon: IconName }[] = [
  { id: "presence", n: "01", get title() { return `${ai()} Presence`; }, get sub() { return `${ai()} & you`; }, icon: "presence" },
  { id: "nexo", n: "02", get title() { return `${ai()} Studio`; }, sub: "Autonomous intelligence & status", icon: "spark" },
  { id: "group", n: "03", title: "Conversation", get sub() { return `You & ${ai()}`; }, icon: "chat" },
  { id: "hub", n: "04", title: "Visual Hub", sub: "Workspaces & every screen", icon: "hub" },
  { id: "memory", n: "05", title: "Memory Studio", get sub() { return `Everything ${ai()} remembers`; }, icon: "memory" },
  { id: "collective", n: "06", title: "Cognitive Engine", get sub() { return `How ${ai()} thinks, remembers & acts`; }, icon: "spark" },
  { id: "evolution", n: "07", title: "Evolution & Learning", get sub() { return `What ${ai()} learns over time`; }, icon: "evolution" },
  { id: "activity", n: "08", title: "Activity Center", sub: "Tasks and this session", icon: "activity" },
  { id: "computer", n: "09", title: "Computer Control", sub: "Files, apps & workflows", icon: "computer" },
  { id: "awareness", n: "10", title: "Awareness Center", get sub() { return `What ${ai()} can see and hear`; }, icon: "radar" },
  { id: "voice", n: "11", title: "Voice Studio", get sub() { return `How ${ai()} sounds and listens`; }, icon: "wave" },
  { id: "personality", n: "12", title: "Personality Studio", get sub() { return `How ${ai()} speaks & adapts`; }, icon: "target" },
  { id: "intelligence", n: "13", title: "Intelligence Center", sub: "Brains, providers & keys", icon: "intelligence" },
  { id: "privacy", n: "14", title: "Privacy & Permissions", sub: "Every switch in one place", icon: "shield" },
  { id: "ambient", n: "15", title: "Ambient Assistant", get sub() { return `${ai()} outside the window`; }, icon: "layers" },
  { id: "world", n: "16", title: "Your World", sub: "Your day at a glance", icon: "world" },
  { id: "settings", n: "17", title: "Settings", sub: "Personalise & manage", icon: "settings" },
  { id: "onboarding", n: "18", title: "Welcome", sub: "Set up in a few steps", icon: "play" },
  { id: "licensing", n: "19", title: "Licensing & Account", sub: "Licence, version, account", icon: "info" },
];

export const screenInfo = (id: Screen) => SCREENS.find((s) => s.id === id)!;
