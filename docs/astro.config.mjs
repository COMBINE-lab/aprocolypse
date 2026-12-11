// @ts-check
import { defineConfig } from 'astro/config';
import starlight from '@astrojs/starlight';

// Published to the `gh-pages` branch and served at https://combine-lab.github.io/aprocolypse/
// (see .github/workflows/deploy-docs.yml). Links between pages include the `/aprocolypse` base.
export default defineConfig({
	site: 'https://combine-lab.github.io',
	base: '/aprocolypse',
	integrations: [
		starlight({
			title: 'aPRocolypse',
			description:
				'Local-first pull request triage for maintainers of open-source scientific software.',
			logo: {
				src: './public/logo-icon.png',
				alt: 'aPRocolypse',
			},
			favicon: '/logo-icon.png',
			social: [
				{
					icon: 'github',
					label: 'GitHub',
					href: 'https://github.com/COMBINE-lab/aprocolypse',
				},
			],
			editLink: {
				baseUrl: 'https://github.com/COMBINE-lab/aprocolypse/edit/main/docs/',
			},
			customCss: ['./src/styles/custom.css'],
			sidebar: [
				{
					label: 'Getting started',
					items: [
						{ label: 'Installation', slug: 'getting-started/installation' },
						{ label: 'Quickstart & demo sandbox', slug: 'getting-started/quickstart' },
					],
				},
				{
					label: 'Guides',
					items: [
						{ label: 'Triage workflow & AST scanner', slug: 'guides/triage-workflow' },
						{ label: 'Composable rule packs', slug: 'guides/composable-rules' },
						{ label: 'Validation gates & hooks', slug: 'guides/validation-gates' },
						{ label: 'AI providers & worktrees', slug: 'guides/ai-providers' },
					],
				},
				{
					label: 'Reference',
					items: [
						{ label: 'Rule pack YAML schema', slug: 'reference/rules-schema' },
						{ label: 'CLI and HTTP API', slug: 'reference/cli-and-api' },
						{
							label: 'GitHub repository',
							link: 'https://github.com/COMBINE-lab/aprocolypse',
							attrs: { target: '_blank' },
						},
					],
				},
			],
		}),
	],
});
