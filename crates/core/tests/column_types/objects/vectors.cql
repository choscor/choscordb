CREATE TABLE {place}.meanings (id int PRIMARY KEY, body text, meaning vector<float, 3>)
GO
INSERT INTO {place}.meanings (id, body, meaning) VALUES (1, 'tea', [0.5, -1.25, 3])
GO
CREATE CUSTOM INDEX meanings_body ON {place}.meanings (body) USING 'StorageAttachedIndex' WITH OPTIONS = {'case_sensitive': 'false'}
GO
CREATE CUSTOM INDEX meanings_near ON {place}.meanings (meaning) USING 'StorageAttachedIndex' WITH OPTIONS = {'similarity_function': 'cosine'}
