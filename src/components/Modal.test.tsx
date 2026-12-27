import { fireEvent, render } from "@testing-library/react";
import { expect, it, vi } from "vitest";
import { Modal } from "./Modal";

it("lets only the front dialog handle Escape", () => {
  const outer = vi.fn(),
    inner = vi.fn();
  render(
    <Modal title="outer" onClose={outer}>
      <Modal title="inner" onClose={inner}>
        content
      </Modal>
    </Modal>,
  );
  fireEvent.keyDown(document, { key: "Escape" });
  expect(inner).toHaveBeenCalledOnce();
  expect(outer).not.toHaveBeenCalled();
});
