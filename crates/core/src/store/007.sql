-- Automatic sorting can also send earlier messages of a conversation, which its
-- dialog did not say. An opt-in given without knowing that has to be given again.
UPDATE accounts SET ai_auto_sort = 0, ai_auto_sort_provider = NULL;
