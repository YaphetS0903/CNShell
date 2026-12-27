import { ChevronRight, MoreHorizontal, Edit3, Trash2 } from "lucide-react";
import { ToolPopover } from "../../components/ToolPopover";
import type { Folder as FolderModel } from "../../types";

type Props = {
  renderConnections?: (id: string) => React.ReactNode;
  folders: FolderModel[];
  activeId: string;
  expanded: Set<string>;
  counts: Map<string, number>;
  onSelect: (id: string) => void;
  onToggle: (id: string) => void;
  onRename: (folder: FolderModel) => void;
  onDelete: (folder: FolderModel) => void;
  onDropConnection: (event: React.DragEvent, folderId: string) => void;
};

export function ConnectionFolderTree({
  renderConnections,
  folders,
  activeId,
  expanded,
  counts,
  onSelect,
  onToggle,
  onRename,
  onDelete,
  onDropConnection,
}: Props) {
  const children = new Map<string | null, FolderModel[]>();
  const ids = new Set(folders.map((folder) => folder.id));
  for (const folder of folders) {
    const parent =
      folder.parentId && ids.has(folder.parentId) ? folder.parentId : null;
    const siblings = children.get(parent);
    if (siblings) siblings.push(folder);
    else children.set(parent, [folder]);
  }
  for (const entries of children.values())
    entries.sort(
      (left, right) =>
        left.sortOrder - right.sortOrder ||
        left.name.localeCompare(right.name, "zh-CN"),
    );
  const render = (folder: FolderModel, depth: number) => {
    const nested = children.get(folder.id) ?? [];
    const expandable =
      nested.length > 0 || Boolean(renderConnections && counts.get(folder.id));
    const isExpanded = expanded.has(folder.id);
    return (
      <div
        key={folder.id}
        role="treeitem"
        aria-expanded={expandable ? isExpanded : undefined}
        aria-selected={activeId === folder.id}
      >
        <div
          className="folder-item"
          style={{ paddingLeft: `${Math.min(depth, 5) * 12}px` }}
          onDragOver={(event) => event.preventDefault()}
          onDrop={(event) => onDropConnection(event, folder.id)}
        >
          <button
            className="folder-disclosure"
            aria-label={
              expandable
                ? `${isExpanded ? "折叠" : "展开"} ${folder.name}`
                : `${folder.name} 没有子文件夹`
            }
            disabled={!expandable}
            onClick={() => onToggle(folder.id)}
          >
            <ChevronRight className={isExpanded ? "expanded" : ""} size={15} />
          </button>
          <button
            aria-label={`${folder.name} ${counts.get(folder.id) ?? 0}`}
            className={activeId === folder.id ? "active" : ""}
            onClick={() => onSelect(folder.id)}
          >
            <strong>{folder.name}</strong>
            <span>{counts.get(folder.id) ?? 0}</span>
          </button>
          <ToolPopover
            label={`${folder.name} 文件夹操作`}
            icon={MoreHorizontal}
            closeOnAction
          >
            <button onClick={() => onRename(folder)}>
              <Edit3 size={14} />
              重命名文件夹
            </button>
            <button className="danger" onClick={() => onDelete(folder)}>
              <Trash2 size={14} />
              删除文件夹
            </button>
          </ToolPopover>
        </div>
        {isExpanded && renderConnections?.(folder.id)}
        {nested.length && isExpanded ? (
          <div role="group">
            {nested.map((child) => render(child, depth + 1))}
          </div>
        ) : null}
      </div>
    );
  };
  return (
    <div role="tree" aria-label="连接文件夹树">
      {(children.get(null) ?? []).map((folder) => render(folder, 0))}
    </div>
  );
}
