-- Replay protection for OpenID Connect back-channel logout tokens (#659):
-- the id (`jti`, stored as its SHA-256) of every accepted token, for as long
-- as the token's age would still be accepted. The hourly housekeeping removes
-- old rows.
CREATE TABLE oidc_logout_tokens (
    jti_hash   TEXT PRIMARY KEY,
    expires_at TIMESTAMPTZ NOT NULL
);
