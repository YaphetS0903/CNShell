-- Old transfers have no trustworthy connection mapping. Never infer it from the active tab.
ALTER TABLE transfer_tasks ADD COLUMN connection_id TEXT;
