-- An administrator may require a new password. Until it is set, the account's sessions may only read
-- who they are, change the password and sign out. Setting any new password clears the requirement.
ALTER TABLE users ADD COLUMN must_change_password boolean NOT NULL DEFAULT false;
