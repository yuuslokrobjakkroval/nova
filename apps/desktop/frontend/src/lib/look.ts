// Backgrounds for rendered exports, mirroring scaler-core style.rs (gradients and flat
// colours from Iitz). CSS versions for the swatches and the preview.

export interface GradientDef {
  id: string;
  name: string;
  top: string;
  bottom: string;
  light: string;
  at: [number, number];
  angle: number;
}

export const GRADIENTS: GradientDef[] = [
  { id: "harbor", name: "Harbor", top: "#3E8C8C", bottom: "#0F3B4A", light: "#CFE3D6", at: [0.2, 0.1], angle: 160 },
  { id: "ember", name: "Ember", top: "#B4442B", bottom: "#3A1410", light: "#F3B562", at: [0.8, 0.15], angle: 200 },
  { id: "slate", name: "Slate", top: "#46566B", bottom: "#1C2430", light: "#9AA8B8", at: [0.15, 0.0], angle: 170 },
  { id: "moss", name: "Moss", top: "#556B2F", bottom: "#1E2A1A", light: "#C9C27A", at: [0.85, 0.05], angle: 190 },
  { id: "rose", name: "Rose", top: "#D2577F", bottom: "#4A1630", light: "#F6C3B5", at: [0.25, 0.0], angle: 165 },
  { id: "sand", name: "Sand", top: "#D9C3A0", bottom: "#8C6B4A", light: "#F4EBDD", at: [0.7, 0.0], angle: 180 },
];

export const COLORS = ["#3E4A4F", "#D9CFC0", "#1F2A44", "#F2F2F2", "#7A3B2E", "#151413"];

/** CSS `background` for a backdrop value: blur, a gradient id or #RRGGBB. */
export function backdropCss(b: string): string {
  const g = GRADIENTS.find((x) => x.id === b);
  if (g)
    return `radial-gradient(ellipse 66% 50% at ${g.at[0] * 100}% ${g.at[1] * 100}%, ${g.light}, transparent), linear-gradient(${g.angle}deg, ${g.top}, ${g.bottom})`;
  if (/^#[0-9a-f]{6}$/i.test(b)) return b;
  // Blurred screen: a dim, soft impression of a desktop.
  return "radial-gradient(circle at 30% 30%, #3b4252, transparent 60%), radial-gradient(circle at 75% 70%, #2e3440, transparent 55%), #1a1d24";
}

export function backdropName(b: string): string {
  if (b === "blur") return "Blurred screen";
  return GRADIENTS.find((x) => x.id === b)?.name ?? b.toUpperCase();
}

/** Click effect colours, as RGB (scaler-core style.rs ClickColor::rgb). */
export const CLICK_RGB: Record<"white" | "yellow" | "teal" | "pink", [number, number, number]> = {
  white: [255, 255, 255],
  yellow: [255, 214, 10],
  teal: [45, 212, 191],
  pink: [255, 64, 160],
};
