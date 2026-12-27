interface SettingsGuard {
  saving: boolean;
  dirty: boolean;
}

let current: SettingsGuard | undefined;

export function registerSettingsGuard(guard: SettingsGuard) {
  current = guard;
  return () => {
    if (current === guard) current = undefined;
  };
}

export const settingsHavePendingWork = () =>
  Boolean(current?.saving || current?.dirty);

export function canLeaveSettings() {
  if (current?.saving) return false;
  return (
    !current?.dirty || confirm("设置中有尚未保存的修改，确定放弃并关闭吗？")
  );
}
