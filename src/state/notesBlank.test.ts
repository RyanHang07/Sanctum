import { describe, expect, it } from "vitest";
import { isBlankNote } from "./notes";

const doc = (content: unknown[]) => JSON.stringify({ type: "doc", content });

describe("isBlankNote", () => {
  it("is blank with nothing written", () => {
    expect(isBlankNote({ title: "", body: "", doc: null })).toBe(true);
    expect(isBlankNote({ title: "  ", body: "\n", doc: doc([{ type: "paragraph" }, { type: "paragraph" }]) })).toBe(true);
  });

  it("isn't blank with a title, text, or anything in the document", () => {
    expect(isBlankNote({ title: "Ideas", body: "", doc: null })).toBe(false);
    expect(isBlankNote({ title: "", body: "x", doc: null })).toBe(false);
    expect(isBlankNote({ title: "", body: "", doc: doc([{ type: "image", attrs: { id: 1 } }]) })).toBe(false);
    expect(isBlankNote({ title: "", body: "", doc: doc([{ type: "horizontalRule" }]) })).toBe(false);
    expect(isBlankNote({ title: "", body: "", doc: "{not json" })).toBe(false);
  });
});
