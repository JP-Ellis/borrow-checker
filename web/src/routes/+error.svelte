<script lang="ts">
import { page } from '$app/state';
</script>

<p class="not-found">
  {page.status === 404 ? 'page not found' : page.error?.message}
</p>
