/** Layers API v1. Editor types only. The runtime calls a synchronous global onEvent. */
type SmoothJson = null | boolean | number | string | SmoothJson[] | { [key: string]: SmoothJson };
type SmoothEvent = {
    readonly api: 1;
    readonly language: "en" | "pl" | "ru";
    readonly settings: Readonly<Record<string, boolean>>;
} & (
    | { type: "start" | "preload" | "preload-cancel" | "visible" | "hidden" | "tick" | "settings" | "click" | "panel-open" | "panel-close"; data: null; action: "" }
    | { type: "button"; data: null; action: string }
    | { type: "window-result"; data: { command: SmoothWindowAction; ok: boolean }; action: string }
    | { type: "media"; data: { title: string; artist: string; playing: boolean } | null; action: "" }
    | { type: "helper"; data: SmoothJson; action: "" }
);
type SmoothWindowAction = "snap-left" | "snap-right" | "center" | "minimize" | "maximize" | "restore";
interface SmoothButton { id: string; label: string; window?: never }
/** Native panel, windows = true and user consent. Layers supplies the command label. */
interface SmoothWindowButton { id: string; window: SmoothWindowAction }
interface SmoothView {
    label?: string;
    title?: string;
    body?: string;
    /** From 0 through 1. */
    progress?: number | null;
    /** Up to six unique IDs, three buttons per row. */
    buttons?: (SmoothButton | SmoothWindowButton)[];
}
type SmoothReply = (SmoothView & { helper?: SmoothJson }) | { error: string };
type SmoothOnEvent = (e: SmoothEvent) => SmoothReply | void;
