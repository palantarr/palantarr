# Using Custom CSS

Part of [Plugins](../../../docs/operating/plugins.md).

**Custom CSS** restyles palantarr with your own CSS.

## Your own CSS

Open **Your settings** and find the **Custom CSS** section, if your
administrator allows it. There you can:

- write CSS, for example overriding colour variables on `:root`;
- turn on **Live preview** to see it before saving;
- **Save CSS**, or **Reset** to remove yours.

Your CSS is layered on top of any site-wide CSS the administrator set, and
applies whenever palantarr loads. CSS
containing `<script>`, `</style>` or null bytes is refused, and there is a
size limit shown beside the editor.

## Theme

Where the plugin is trusted to run in-app, **Custom CSS** is also offered as a
theme under **Your settings → Theme**.
