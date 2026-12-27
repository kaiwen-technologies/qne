-- Lease recovery and the limit per module look only at running jobs.
CREATE INDEX job_running ON job (owner_module, lease_expires_at) WHERE state = 'running';
