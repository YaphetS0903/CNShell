import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { ConnectionFolderTree } from "./ConnectionFolderTree";

describe("ConnectionFolderTree", () => {
  it("expands nested folders and selects children", async () => {
    const onSelect = vi.fn();
    const onToggle = vi.fn();
    const folders = [
      { id: "root", name: "生产", parentId: null, sortOrder: 0 },
      { id: "child", name: "华南", parentId: "root", sortOrder: 0 },
    ];
    const props = {
      folders,
      activeId: "",
      expanded: new Set<string>(),
      counts: new Map([["child", 2]]),
      onSelect,
      onToggle,
      onRename: vi.fn(),
      onDelete: vi.fn(),
      onDropConnection: vi.fn(),
    };
    const view = render(<ConnectionFolderTree {...props} />);
    await userEvent.click(screen.getByRole("button", { name: "展开 生产" }));
    expect(onToggle).toHaveBeenCalledWith("root");
    view.rerender(
      <ConnectionFolderTree
        {...props}
        activeId="child"
        expanded={new Set(["root"])}
      />,
    );
    await userEvent.click(screen.getByRole("button", { name: /^华南 2$/ }));
    expect(onSelect).toHaveBeenCalledWith("child");
    expect(screen.getAllByRole("treeitem").at(-1)).toHaveAttribute(
      "aria-selected",
      "true",
    );
  });

  it("opens a folder menu without immediately renaming or deleting a folder", async () => {
    const folder = { id: "group", name: "生产", parentId: null, sortOrder: 0 };
    const onRename = vi.fn(),
      onDelete = vi.fn();
    render(
      <ConnectionFolderTree
        folders={[folder]}
        activeId=""
        expanded={new Set()}
        counts={new Map()}
        onToggle={vi.fn()}
        onSelect={vi.fn()}
        onRename={onRename}
        onDelete={onDelete}
        onDropConnection={vi.fn()}
      />,
    );
    const actions = screen.getByLabelText("生产 文件夹操作");
    await userEvent.click(actions);
    expect(onRename).not.toHaveBeenCalled();
    expect(onDelete).not.toHaveBeenCalled();
    await userEvent.click(screen.getByRole("button", { name: "重命名文件夹" }));
    expect(onRename).toHaveBeenCalledWith(folder);
    expect(actions.parentElement).not.toHaveAttribute("open");
    await userEvent.click(actions);
    await userEvent.click(screen.getByRole("button", { name: "删除文件夹" }));
    expect(onDelete).toHaveBeenCalledWith(folder);
  });
});
