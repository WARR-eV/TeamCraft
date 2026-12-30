-- A security notice that goes to another address than the account has now
-- (#438): when an administrator changes a member's e-mail address, the old
-- address is told. NULL = the address of the account, as for every other
-- notification.
ALTER TABLE notifications ADD COLUMN email_to TEXT;
