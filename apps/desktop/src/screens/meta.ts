import type { IconName } from "../components/Icon";

export type Screen =
  | "presence" | "sharee" | "nexa" | "group" | "hub" | "memory" | "collective" | "evolution" | "activity"
  | "computer" | "awareness" | "voice" | "personality" | "intelligence" | "privacy" | "ambient" | "world"
  | "settings" | "onboarding" | "licensing";

export type Mode = "world" | "collaborate" | "analyze" | "create" | "automate";

/** The 20 screens of the design coverage matrix, in its order. */
export const SCREENS: { id: Screen; n: string; title: string; sub: string; icon: IconName }[] = [
  { id: "presence", n: "01", title: "Dual Presence", sub: "Sharee, Nexa & you", icon: "presence" },
  { id: "sharee", n: "02", title: "Sharee", sub: "Calm, precise · leads", icon: "user" },
  { id: "nexa", n: "03", title: "Nexa", sub: "Warm, charming · listens", icon: "user" },
  { id: "group", n: "04", title: "Group Conversation", sub: "You, Sharee and Nexa", icon: "users" },
  { id: "hub", n: "05", title: "Visual Hub", sub: "Workspaces & every screen", icon: "hub" },
  { id: "memory", n: "06", title: "Memory Studio", sub: "Everything they remember", icon: "memory" },
  { id: "collective", n: "07", title: "Collective Intelligence", sub: "How the two minds work together", icon: "spark" },
  { id: "evolution", n: "08", title: "Evolution & Learning", sub: "What they learn over time", icon: "evolution" },
  { id: "activity", n: "09", title: "Activity Center", sub: "Tasks and this session", icon: "activity" },
  { id: "computer", n: "10", title: "Computer Control", sub: "Files, apps & workflows", icon: "computer" },
  { id: "awareness", n: "11", title: "Awareness Center", sub: "What they can see and hear", icon: "radar" },
  { id: "voice", n: "12", title: "Voice Studio", sub: "How they sound and listen", icon: "wave" },
  { id: "personality", n: "13", title: "Personality Studio", sub: "Who they are", icon: "target" },
  { id: "intelligence", n: "14", title: "Intelligence Center", sub: "Brains, providers & keys", icon: "intelligence" },
  { id: "privacy", n: "15", title: "Privacy & Permissions", sub: "Every switch in one place", icon: "shield" },
  { id: "ambient", n: "16", title: "Ambient Assistant", sub: "Nexonic outside the window", icon: "layers" },
  { id: "world", n: "17", title: "Your World", sub: "Your day at a glance", icon: "world" },
  { id: "settings", n: "18", title: "Settings", sub: "Personalise & manage", icon: "settings" },
  { id: "onboarding", n: "19", title: "Welcome", sub: "Set up in a few steps", icon: "play" },
  { id: "licensing", n: "20", title: "Licensing & Account", sub: "Licence, version, account", icon: "info" },
];

export const screenInfo = (id: Screen) => SCREENS.find((s) => s.id === id)!;
