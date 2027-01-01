// The listing's picture: a made-up services.yaml, its services as tiles.
import { listing } from '@palantarr/e2e/listing';

const servicesYaml = `
- Media:
    - Photos: { href: https://photos.example, description: Albums and backups }
    - Radio: { href: https://radio.example, description: Stations and recordings }
- Home:
    - Recipes: { href: https://recipes.example, description: What to cook }
    - Heating: { href: https://heating.example, description: Rooms and schedules }
- Machines:
    - Backups: { href: https://backups.example, description: Last night's run }
    - Printer: { href: https://printer.example, description: Queue and ink }
`;

listing('homepage-integration', { settings: () => ({ servicesYaml }) }, async ({ view }) => {
  await view(['dashboard', 'services', 'palantarr-dashboard'], ['Photos', 'Printer'], 'homepage-integration-services');
});
