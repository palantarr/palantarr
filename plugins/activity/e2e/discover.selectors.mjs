// What Discover's Retention rules tab is checked by (ui/discover.js).

/** The screen's element. */
export const DISCOVER = 'palantarr-discover';
/** A card's cover, when its title has an image. */
export const COVER = 'img.dc-cover';
/** The lists' backend route, as the app sends it. */
export const LISTS_CALL = '/api/v1/plugins/activity/app/discover';
/** The saved rules' backend route, as the app sends it. */
export const RULES_CALL = '/api/v1/plugins/activity/app/retention/rules';
/** The preview's backend route. */
export const PREVIEW_CALL = '/api/v1/plugins/activity/app/retention/preview';
/** A rule's row: its name box. */
export const RULE_NAME = 'input[placeholder="Rule name"]';
/** A rule's media type, days and minimum GB boxes. */
export const RULE_MEDIA_TYPE = 'input[placeholder="media_type (any)"]';
export const RULE_DAYS = 'input[placeholder="Days"]';
export const RULE_MIN_GB = 'input[placeholder="Min GB"]';
/** One rule's row. */
export const RULE_ROW = `.row:has(${RULE_NAME})`;
/** The tab's notice when the saved rules can't be read. */
export const RULES_UNREAD = /Couldn't load retention rules/;
