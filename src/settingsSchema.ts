import { z } from "zod";
import schema from "../crates/runtime/src/config/settings.json";

const label = z.string().min(1);
const field = z.object({
  key: label,
  label,
  description: label.optional(),
  default: z.string(),
});
const control = z.discriminatedUnion("kind", [
  field
    .extend({
      kind: z.enum([
        "text",
        "checkbox",
        "targets",
        "theme",
        "channel",
        "sound",
      ]),
    })
    .strict(),
  field
    .extend({ kind: z.literal("channels"), choices: z.enum(["bid", "drop"]) })
    .strict(),
  field
    .extend({
      kind: z.literal("integer"),
      max: z.number().int().nonnegative().max(0xffffffff),
      optional: z.boolean().default(false),
    })
    .strict(),
]);
const block = z
  .object({
    heading: label.optional(),
    intro: label.optional(),
    example: label.optional(),
    fields: z.array(control).nonempty(),
    description: label.optional(),
    note: label.optional(),
  })
  .strict();
const page = z.object({ label, blocks: z.array(block).nonempty() }).strict();
const group = z.object({ label, pages: z.array(page).nonempty() }).strict();

export type Setting = z.infer<typeof control>;
export const settingsGroups = z.array(group).nonempty().parse(schema);
export const settingsPages = settingsGroups.flatMap((group) => group.pages);

export function list(value: string) {
  return value
    .split(",")
    .map((s) => s.trim())
    .filter(Boolean);
}

// Match Rust's unsigned parsing, including leading '+' and legacy comma lists.
function unsigned(value: string, max: number) {
  return /^\+?[0-9]+$/.test(value) && Number(value) <= max;
}

export function validateSetting(field: Setting, value: string) {
  if (field.kind === "integer") {
    if (field.optional && value === "") return;
    if (!unsigned(value, field.max))
      return `${field.label} must be a whole number from 0 to ${field.max}${field.optional ? " or blank" : ""}.`;
  }
  if (field.kind === "targets") {
    const targets = list(value);
    if (
      !targets.length ||
      targets.some((v) => !unsigned(v, 0xffffffff) || Number(v) === 0)
    )
      return "Enter one or more positive roll targets separated by commas.";
  }
}
